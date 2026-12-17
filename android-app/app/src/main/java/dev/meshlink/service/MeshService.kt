package dev.meshlink.service

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.app.Service
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.projection.MediaProjectionManager
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.widget.Toast
import dev.meshlink.ble.WakeGattClient
import dev.meshlink.ble.WakeGattServer
import dev.meshlink.clip.ClipCaptureActivity
import dev.meshlink.clip.ClipboardBridge
import dev.meshlink.clip.ScreenshotObserver
import dev.meshlink.clip.adb.FocusOverlay
import dev.meshlink.clip.adb.LogcatClipWatcher
import dev.meshlink.core.EngineBridge
import dev.meshlink.core.MeshIpc
import dev.meshlink.widget.HomeCall
import dev.meshlink.widget.HomeClip
import dev.meshlink.widget.HomeLog
import dev.meshlink.widget.HomeNotif
import dev.meshlink.widget.HomePeer
import dev.meshlink.widget.HomeSms
import dev.meshlink.widget.HomeTransfer
import dev.meshlink.widget.HomeWidgetData
import dev.meshlink.widget.HomeWidgets
import dev.meshlink.core.MeshPrefs
import dev.meshlink.discovery.NsdDiscovery
import dev.meshlink.hotspot.HotspotJoiner
import dev.meshlink.hotspot.P2pGroupHost
import dev.meshlink.notif.MeshNotificationListener
import dev.meshlink.notif.OtpExtractor
import dev.meshlink.screen.ScreenCaptureManager
import dev.meshlink.telephony.CallAudioMonitor
import dev.meshlink.telephony.CallController
import dev.meshlink.telephony.CallMonitor
import dev.meshlink.telephony.PhoneDirectory
import dev.meshlink.telephony.SmsHistory
import dev.meshlink.telephony.SmsBridge
import dev.meshlink.ui.MainActivity
import org.json.JSONArray
import org.json.JSONObject
import uniffi.meshlink_ffi.EngineCallback
import uniffi.meshlink_ffi.FfiCallLogEntry
import uniffi.meshlink_ffi.FfiContact
import uniffi.meshlink_ffi.FfiHotspotInfo
import uniffi.meshlink_ffi.FfiNotifAction
import uniffi.meshlink_ffi.FfiPeer
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicReference

/**
 * Long-lived Foreground Service (`foregroundServiceType="connectedDevice"`, isolated `:svc`
 * process). Owns the Rust engine, LAN discovery, clipboard capture (all modes), mirrored
 * notifications, file transfer tracking, and the phone's cellular/BLE bridge. Everything keeps
 * working with the UI process killed. Never imports Compose or `androidx.lifecycle` (AGENTS.md §1 & §4).
 */
class MeshService : Service(), EngineCallback {

    private val main = Handler(Looper.getMainLooper())
    private lateinit var ioThread: HandlerThread
    private lateinit var io: Handler

    private lateinit var prefs: MeshPrefs
    @Volatile
    private var currentPrefs = MeshPrefs.Snapshot()

    private lateinit var engine: EngineBridge
    private lateinit var clipboard: ClipboardBridge
    private lateinit var smsBridge: SmsBridge
    private lateinit var callController: CallController
    private lateinit var directory: PhoneDirectory
    private lateinit var smsHistory: SmsHistory
    private lateinit var sharedFiles: SharedFiles
    private lateinit var hotspotHost: P2pGroupHost
    private lateinit var mirror: MirrorNotifier
    private lateinit var ringer: DeviceRinger
    private lateinit var focusOverlay: FocusOverlay
    private lateinit var transfers: FileTransfers
    private var nsd: NsdDiscovery? = null
    private var screenshotObserver: ScreenshotObserver? = null
    private var screenshotRegistered = false
    private var clipListenerRegistered = false
    private var silent: LogcatClipWatcher? = null
    private var callMonitor: CallMonitor? = null
    private var dialWatch: Runnable? = null
    private var callAudio: CallAudioMonitor? = null
    private var wakeGattServer: WakeGattServer? = null
    private var wakeClient: WakeGattClient? = null
    private var hotspotJoiner: HotspotJoiner? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private var listenPort = 0
    private var ringingFrom: String? = null

    private val clipListener = ClipboardManager.OnPrimaryClipChangedListener {
        if (!currentPrefs.syncClipboard) return@OnPrimaryClipChangedListener
        // Only delivered while a MeshLink window has focus; otherwise ClipboardService logs
        // the denial that the silent watcher listens for (that is why it stays registered).
        main.post { captureFocusedClipboard(explicit = false) }
    }

    private val isPhone: Boolean
        get() = packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)

    private val connectedPeers = ConcurrentHashMap<String, FfiPeer>()
    private val history = ArrayDeque<HistItem>()
    private val cachedContacts = ArrayList<FfiContact>()
    private val cachedCallLog = ArrayList<FfiCallLogEntry>()
    private val activityLog = ArrayDeque<ActivityEntry>()
    private val transferHistory = ArrayDeque<TransferRecord>()

    // Home-screen widget state: only what the widget shows that the service did not already keep.
    @Volatile
    private var hotspotStatusText = "Idle"

    @Volatile
    private var hotspotSsid: String? = null
    private val recentSms = ArrayDeque<HomeSms>()
    private var widgetConfigStamp = ""
    private var lastTransferBroadcastMs = 0L
    private var uiVisible = false
    private var overlayMisses = 0

    // Bounded app icon cache (max 64 packages) and session broadcast set (reset on peer connect).
    private val iconLock = Any()
    private val iconShaCache = object : LinkedHashMap<String, ByteArray>(MAX_ICON_CACHE, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ByteArray>?): Boolean =
            size > MAX_ICON_CACHE
    }
    private val iconSentThisSession = HashSet<String>()

    // Up to 40 active mirrored notifications (newest first, replacing same key).
    private data class MirroredNotif(
        val fromId: String,
        val fromName: String,
        val fromPlatform: String,
        val key: String,
        val appPackage: String,
        val appName: String,
        val title: String,
        val body: String,
        val timestampMs: Long,
        val actions: List<Pair<String, Boolean>>,
        val otp: String?,
        val iconPath: String?,
    )
    private val mirroredNotifs = ArrayDeque<MirroredNotif>()

    private data class ActivityEntry(
        val timestampMs: Long,
        val category: String,
        val summary: String,
    )

    private data class TransferRecord(
        val key: String,
        val peerId: String,
        val peerName: String,
        val name: String,
        val done: Long,
        val total: Long,
        val incoming: Boolean,
        val state: String, // "active" | "done" | "failed"
        val reason: String?,
        val timestampMs: Long,
    )

    // Active call tracking for non-optimistic Answer -> Answering... -> Connected transitions.
    private var activeCallFromId: String? = null
    private var activeCallId: Int = 0
    private var activeCallState: String = "idle"
    private var activeCallNumber: String? = null
    private var activeCallContactName: String? = null
    private var activeCallSpeakerOn: Boolean = false
    private var activeCallMuted: Boolean = false

    // Live screen sharing state (MediaProjection sender + atomic-file viewer).
    private var screenCapture: ScreenCaptureManager? = null
    private var isScreenSharing = false
    private var screenViewingFromId: String? = null
    private var screenViewingFromName: String? = null
    private var screenRequestFromId: String? = null
    private var screenRequestFromName: String? = null
    private var lastScreenFramePath: String? = null
    private var lastScreenSeq = 0
    private var lastScreenWidth = 0
    private var lastScreenHeight = 0

    private data class PendingScreenFrame(
        val fromId: String,
        val seq: Int,
        val width: Int,
        val height: Int,
        val data: ByteArray,
    )
    private val pendingScreenFrame = AtomicReference<PendingScreenFrame?>(null)
    private val screenViewerGen = java.util.concurrent.atomic.AtomicLong(0L)

    /** Phone: device that answered the current call (it alone may hang up). */
    @Volatile
    private var callOwner: String? = null

    /** Tablet: id of the call this device answered (keep its in-call controls). */
    @Volatile
    private var answeredHereCallId: Int? = null
    private val probeRunnable = Runnable {
        if (currentPrefs.syncClipboard) silent?.probe()
    }

    /** Images recently sent or received, to recognise re-encoded echoes from OEM clipboard sync. */
    private data class RecentImage(val w: Int, val h: Int, val size: Int, val atMs: Long)
    private val recentImages = ArrayDeque<RecentImage>()

    private data class HistItem(
        val isImage: Boolean,
        val origin: String,
        val preview: String,
        val text: String?,
        val imagePath: String?,
    )

    fun isMirrorNotificationsEnabled(): Boolean = currentPrefs.mirrorNotifications

    override fun onCreate() {
        super.onCreate()
        instance = this
        prefs = MeshPrefs(this)
        currentPrefs = prefs.loadSnapshot()
        startForegroundNotification()
        widgetConfigStamp = widgetStamp(resources.configuration)

        ioThread = HandlerThread("meshlink-io").apply { start() }
        io = Handler(ioThread.looper)

        clipboard = ClipboardBridge(this)
        smsBridge = SmsBridge(this)
        callController = CallController(this, smsBridge)
        directory = PhoneDirectory(this)
        smsHistory = SmsHistory(this)
        sharedFiles = SharedFiles(this)
        hotspotHost = P2pGroupHost(this)
        mirror = MirrorNotifier(this)
        ringer = DeviceRinger(this) {
            main.post {
                ringingFrom = null
                mirror.clearRinging()
                broadcastState()
            }
        }
        focusOverlay = FocusOverlay(this)
        transfers = FileTransfers(this)
        engine = EngineBridge(this, isTablet = !isPhone, callback = this)
        engine.start()
        engine.setDownloadDir(transfers.stagingDir.absolutePath)
        if (currentPrefs.connectionsPaused) {
            engine.setPaused(true)
        }
        KeepAliveJob.schedule(this)

        silent = LogcatClipWatcher(
            this,
            onClipChanged = { onSilentClipTrigger() },
            onStatusChanged = { status -> onSilentStatus(status) },
        )
        screenshotObserver = ScreenshotObserver(this, ioThread) { uri ->
            if (!currentPrefs.syncClipboard) return@ScreenshotObserver
            clipboard.loadImageBytes(uri)?.let { bytes -> main.post { handleLocalImage(bytes, explicit = false) } }
        }
        applyClipboardSyncPref()

        registerNetworkCallback()

        // Phone-only cellular & BLE peripheral bridge
        if (isPhone) {
            callAudio = CallAudioMonitor(this) { snap ->
                engine.broadcastCallAudioStatus(
                    snap.bluetoothOn,
                    snap.hfpConnected,
                    snap.scoDevice,
                    snap.route,
                    snap.inCall,
                )
            }.also { it.start() }
            callMonitor = CallMonitor(this) { callId, state, number, name ->
                callAudio?.refresh()
                if (state == "idle" || state == "ringing") {
                    callOwner = null
                    activeCallSpeakerOn = false
                    activeCallMuted = false
                }
                if (state == "idle") {
                    callController.onCallIdle()
                }
                engine.broadcastCallEvent(callId, state, number, name)
                main.post {
                    activeCallFromId = engine.localDeviceId()
                    activeCallId = callId
                    activeCallState = state
                    activeCallNumber = number
                    activeCallContactName = name
                    when (state) {
                        "ringing" -> recordActivity("Calls", "Incoming call on this phone")
                        "offhook" -> recordActivity("Calls", "Call connected")
                        "idle" -> recordActivity("Calls", "Call ended")
                    }
                    sendCallBroadcast(
                        fromId = engine.localDeviceId(),
                        callId = callId,
                        state = state,
                        number = number,
                        contactName = name,
                        ownedHere = true,
                    )
                }
            }

            wakeGattServer = WakeGattServer(this) { rawCmd, respond ->
                val verified = engine.verifyBleWakeCmd(rawCmd) ?: return@WakeGattServer
                hotspotHost.startHotspot(engine.listenPort()) { info, err ->
                    if (info != null) {
                        engine.encryptBleHotspotResp(verified.deviceId, info)?.let(respond)
                        main.post {
                            recordActivity("Mesh", "Started Wi-Fi Direct hotspot via BLE wake")
                            broadcastHotspotInfo(info)
                        }
                    } else if (err != null) {
                        main.post { hotspotStatus(err) }
                    }
                }
            }
            refreshPermissionGatedComponents()
        }

        recordActivity(
            "Mesh",
            if (currentPrefs.connectionsPaused) "Service started (paused)" else "MeshLink service started"
        )
        updateForegroundText()
        broadcastState()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            MeshIpc.ACTION_SET_PAUSED -> {
                val paused = intent.getBooleanExtra(MeshIpc.EXTRA_PAUSED, !currentPrefs.connectionsPaused)
                applyPausedState(paused)
            }
            MeshIpc.ACTION_UPDATE_PREFS -> {
                val prev = currentPrefs
                val next = MeshPrefs.Snapshot(
                    themeMode = MeshPrefs.normalizeTheme(
                        intent.getStringExtra(MeshIpc.EXTRA_PREF_THEME) ?: prev.themeMode
                    ),
                    connectionsPaused = if (intent.hasExtra(MeshIpc.EXTRA_PAUSED)) {
                        intent.getBooleanExtra(MeshIpc.EXTRA_PAUSED, prev.connectionsPaused)
                    } else prev.connectionsPaused,
                    mirrorNotifications = if (intent.hasExtra(MeshIpc.EXTRA_PREF_MIRROR_NOTIFS)) {
                        intent.getBooleanExtra(MeshIpc.EXTRA_PREF_MIRROR_NOTIFS, prev.mirrorNotifications)
                    } else prev.mirrorNotifications,
                    syncClipboard = if (intent.hasExtra(MeshIpc.EXTRA_PREF_SYNC_CLIP)) {
                        intent.getBooleanExtra(MeshIpc.EXTRA_PREF_SYNC_CLIP, prev.syncClipboard)
                    } else prev.syncClipboard,
                    playRingSound = if (intent.hasExtra(MeshIpc.EXTRA_PREF_PLAY_RING)) {
                        intent.getBooleanExtra(MeshIpc.EXTRA_PREF_PLAY_RING, prev.playRingSound)
                    } else prev.playRingSound,
                    shareFiles = if (intent.hasExtra(MeshIpc.EXTRA_PREF_SHARE_FILES)) {
                        intent.getBooleanExtra(MeshIpc.EXTRA_PREF_SHARE_FILES, prev.shareFiles)
                    } else prev.shareFiles,
                )
                prefs.update(next)
                currentPrefs = next
                if (next.connectionsPaused != prev.connectionsPaused) {
                    applyPausedState(next.connectionsPaused, alreadyPersisted = true)
                }
                if (next.syncClipboard != prev.syncClipboard) {
                    applyClipboardSyncPref()
                    recordActivity(
                        "Clipboard",
                        if (next.syncClipboard) "Clipboard sync enabled" else "Clipboard sync disabled"
                    )
                }
                if (next.mirrorNotifications != prev.mirrorNotifications) {
                    recordActivity(
                        "Alerts",
                        if (next.mirrorNotifications) "Notification mirroring enabled" else "Notification mirroring disabled"
                    )
                }
                if (next.playRingSound != prev.playRingSound) {
                    recordActivity(
                        "Mesh",
                        if (next.playRingSound) "Find My Device sound enabled" else "Find My Device sound muted (flash only)"
                    )
                }
                broadcastState()
            }
            MeshIpc.ACTION_FS_LIST, MeshIpc.ACTION_FS_GET -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val path = intent.getStringExtra(MeshIpc.EXTRA_FS_PATH).orEmpty()
                val req = intent.getIntExtra(MeshIpc.EXTRA_FS_REQUEST, 0)
                if (intent.action == MeshIpc.ACTION_FS_LIST) {
                    engine.requestFsList(to, req, path, intent.getIntExtra(MeshIpc.EXTRA_FS_OFFSET, 0))
                } else {
                    engine.requestFsFile(to, req, path)
                }
            }
            MeshIpc.ACTION_DISCONNECT_PEER -> {
                val deviceId = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val name = peerName(deviceId)
                engine.disconnectPeer(deviceId)
                recordActivity("Devices", "Disconnected from $name")
                broadcastState()
            }
            MeshIpc.ACTION_REMOVE_PEER -> {
                val deviceId = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                // Let `onPeerRemoved` be the single source of truth after the Rust engine
                // removes the peer from `PeerTable`, ensuring accurate persistence & one activity row.
                engine.removePeer(deviceId)
            }
            MeshIpc.ACTION_CLEAR_ACTIVITY -> {
                activityLog.clear()
                broadcastState()
            }
            MeshIpc.ACTION_CLEAR_NOTIFS -> {
                val copy = mirroredNotifs.toList()
                mirroredNotifs.clear()
                for (n in copy) {
                    mirror.cancelByKey(n.key)
                    if (n.fromId.isNotEmpty()) {
                        engine.sendNotifRemoved(n.fromId, n.key)
                    }
                }
                recordActivity("Alerts", "Cleared mirrored notifications")
                broadcastNotifs()
            }
            MeshIpc.ACTION_SEND_CLIP_TEXT -> {
                val explicit = intent.getBooleanExtra(MeshIpc.EXTRA_EXPLICIT, true)
                intent.getStringExtra(MeshIpc.EXTRA_TEXT)?.let { handleLocalText(it, explicit) }
            }
            MeshIpc.ACTION_SEND_CLIP_IMAGE -> {
                val explicit = intent.getBooleanExtra(MeshIpc.EXTRA_EXPLICIT, true)
                intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH)?.let { path ->
                    io.post {
                        val file = File(path)
                        if (file.exists() && file.parentFile == File(cacheDir, "clip")) {
                            val bytes = file.readBytes()
                            file.delete()
                            main.post { handleLocalImage(bytes, explicit) }
                        }
                    }
                }
            }
            MeshIpc.ACTION_RECOPY -> recopy(
                intent.getIntExtra(MeshIpc.EXTRA_INDEX, -1),
                if (intent.hasExtra(MeshIpc.EXTRA_CLIP_HASH)) intent.getIntExtra(MeshIpc.EXTRA_CLIP_HASH, 0) else null,
            )
            MeshIpc.ACTION_CLEAR_HISTORY -> {
                history.clear()
                io.post { clipboard.clearCachedImages() }
                recordActivity("Clipboard", "Cleared clipboard history")
                broadcastState()
            }
            MeshIpc.ACTION_PAIR_URI -> {
                intent.getStringExtra(MeshIpc.EXTRA_URI)?.let {
                    if (engine.pairWithUri(it)) {
                        recordActivity("Devices", "Pairing request initiated")
                    }
                }
            }
            MeshIpc.ACTION_REQUEST_QR -> {
                val uri = engine.startQrPairing() ?: return START_STICKY
                sendBroadcast(Intent(MeshIpc.BROADCAST_QR_READY).apply {
                    setPackage(packageName)
                    putExtra(MeshIpc.EXTRA_URI, uri)
                })
            }
            MeshIpc.ACTION_CALL_CMD, MeshIpc.ACTION_MIRROR_CALL -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val callId = intent.getIntExtra(MeshIpc.EXTRA_CALL_ID, 0)
                val action = intent.getStringExtra(MeshIpc.EXTRA_CALL_ACTION) ?: return START_STICKY
                val sms = intent.getStringExtra(MeshIpc.EXTRA_SMS_BODY)
                val localId = engine.localDeviceId()
                if (isPhone && (to == localId || to.isEmpty())) {
                    // Local call control on the Phone itself.
                    val ok = callController.handleCommand(action, activeCallNumber, sms, remoteOrigin = false)
                    when {
                        // Ending a dial that never started: nothing else will clear its card.
                        action == "hangup" || action == "decline" ->
                            callMonitor?.let { it.cancelUnstartedCall(it.callId) }
                        action == "answer" && ok -> {
                            activeCallState = "answering"
                            sendCallBroadcast(
                                fromId = localId,
                                callId = callId,
                                state = "answering",
                                number = activeCallNumber,
                                contactName = activeCallContactName,
                                ownedHere = true,
                            )
                        }
                        action in setOf("speaker_on", "speaker_off", "mute_on", "mute_off") && ok -> {
                            when (action) {
                                "speaker_on" -> activeCallSpeakerOn = true
                                "speaker_off" -> activeCallSpeakerOn = false
                                "mute_on" -> activeCallMuted = true
                                "mute_off" -> activeCallMuted = false
                            }
                            sendCallBroadcast(
                                fromId = localId,
                                callId = activeCallId,
                                state = activeCallState,
                                number = activeCallNumber,
                                contactName = activeCallContactName,
                                ownedHere = true,
                            )
                        }
                    }
                } else {
                    engine.sendCallCommand(to, callId, action, sms)
                    when (action) {
                        "answer" -> {
                            // Non-optimistic: show "Answering…" until Phone confirms CallEvent::OffHook!
                            answeredHereCallId = callId
                            activeCallFromId = to
                            activeCallId = callId
                            activeCallState = "answering"
                            activeCallSpeakerOn = true
                            activeCallMuted = false
                            val who = activeCallContactName ?: activeCallNumber ?: "Incoming call"
                            mirror.showAnswering(to, peerName(to), callId, who)
                            recordActivity("Calls", "Sent answer command to ${peerName(to)}")
                            sendCallBroadcast(
                                fromId = to,
                                callId = callId,
                                state = "answering",
                                number = activeCallNumber,
                                contactName = activeCallContactName,
                                ownedHere = true,
                            )
                        }
                        "speaker_on", "speaker_off", "mute_on", "mute_off" -> {
                            when (action) {
                                "speaker_on" -> activeCallSpeakerOn = true
                                "speaker_off" -> activeCallSpeakerOn = false
                                "mute_on" -> activeCallMuted = true
                                "mute_off" -> activeCallMuted = false
                            }
                            sendCallBroadcast(
                                fromId = to,
                                callId = activeCallId,
                                state = activeCallState,
                                number = activeCallNumber,
                                contactName = activeCallContactName,
                                ownedHere = true,
                            )
                        }
                        "silence" -> {
                            recordActivity("Calls", "Silenced ringer on ${peerName(to)}")
                        }
                        else -> {
                            answeredHereCallId = null
                            activeCallState = "ended"
                            activeCallSpeakerOn = false
                            activeCallMuted = false
                            mirror.clearCall()
                            recordActivity("Calls", "Sent $action command to ${peerName(to)}")
                            sendCallBroadcast(
                                fromId = to,
                                callId = callId,
                                state = "ended",
                                number = activeCallNumber,
                                contactName = activeCallContactName,
                                ownedHere = false,
                            )
                        }
                    }
                }
            }
            MeshIpc.ACTION_DIAL_NUMBER -> {
                val num = intent.getStringExtra(MeshIpc.EXTRA_PHONE_NUMBER)?.trim().orEmpty()
                if (num.isNotEmpty()) {
                    if (isPhone) {
                        val seededId = callMonitor?.seedOutgoingCall(num) ?: activeCallId
                        if (callController.placeCall(num, remoteHandsFree = false)) {
                            activeCallFromId = engine.localDeviceId()
                            activeCallId = seededId
                            activeCallState = "dialing"
                            activeCallNumber = num
                            activeCallContactName = null
                            activeCallSpeakerOn = false
                            activeCallMuted = false
                            recordActivity("Calls", "Placed outgoing call on this phone")
                            sendCallBroadcast(
                                fromId = engine.localDeviceId(),
                                callId = activeCallId,
                                state = "dialing",
                                number = num,
                                contactName = null,
                                ownedHere = true,
                            )
                            watchDial(seededId)
                        } else {
                            callMonitor?.cancelUnstartedCall(seededId)
                        }
                    } else {
                        val phonePeer = connectedPeers.values.firstOrNull { it.platform == "android_phone" }
                        if (phonePeer != null) {
                            engine.sendDial(phonePeer.deviceId, num)
                            activeCallFromId = phonePeer.deviceId
                            activeCallId = 0
                            activeCallState = "dialing"
                            activeCallNumber = num
                            activeCallContactName = null
                            activeCallSpeakerOn = true
                            activeCallMuted = false
                            recordActivity("Calls", "Requested outgoing call via ${phonePeer.name}")
                            sendCallBroadcast(
                                fromId = phonePeer.deviceId,
                                callId = 0,
                                state = "dialing",
                                number = num,
                                contactName = null,
                                ownedHere = true,
                            )
                        }
                    }
                }
            }
            MeshIpc.ACTION_SYNC_PHONE_DATA -> syncPhoneDirectory()
            MeshIpc.ACTION_SMS_EVENT -> {
                if (!currentPrefs.mirrorNotifications) return START_STICKY
                val addr = intent.getStringExtra(MeshIpc.EXTRA_PHONE_NUMBER) ?: return START_STICKY
                val body = intent.getStringExtra(MeshIpc.EXTRA_SMS_BODY) ?: return START_STICKY
                // With notification access the Messages app's notification is mirrored instead
                // (it also covers RCS and supports inline reply), so avoid a duplicate alert.
                if (MeshNotificationListener.instance == null) {
                    engine.broadcastSmsEvent(0L, addr, body, null)
                }
            }
            MeshIpc.ACTION_SMS_SEND -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val addr = intent.getStringExtra(MeshIpc.EXTRA_PHONE_NUMBER) ?: return START_STICKY
                val body = intent.getStringExtra(MeshIpc.EXTRA_SMS_BODY) ?: return START_STICKY
                if (isPhone && (to.isEmpty() || to == engine.localDeviceId())) {
                    smsBridge.sendSms(addr, body, null)
                } else {
                    engine.sendSmsCommand(to, addr, body)
                }
                recordActivity("Calls", "Sent SMS message")
            }
            MeshIpc.ACTION_NOTIF_POST -> {
                if (!currentPrefs.mirrorNotifications) return START_STICKY
                val key = intent.getStringExtra(MeshIpc.EXTRA_NOTIF_KEY) ?: return START_STICKY
                val pkg = intent.getStringExtra(MeshIpc.EXTRA_APP_PKG).orEmpty()
                val app = intent.getStringExtra(MeshIpc.EXTRA_APP_NAME).orEmpty()
                val title = intent.getStringExtra(MeshIpc.EXTRA_TITLE).orEmpty()
                val text = intent.getStringExtra(MeshIpc.EXTRA_TEXT).orEmpty()
                val titles = intent.getStringArrayListExtra(MeshIpc.EXTRA_ACTION_TITLES).orEmpty()
                val replies = intent.getBooleanArrayExtra(MeshIpc.EXTRA_ACTION_IS_REPLY) ?: BooleanArray(0)
                val iconPath = intent.getStringExtra(MeshIpc.EXTRA_ICON_PATH)
                val actions = titles.mapIndexed { i, t -> t to (replies.getOrNull(i) == true) }
                io.post {
                    val iconSha = ensureIconBroadcast(pkg, iconPath)
                    engine.broadcastNotif(key, pkg, app, title, text, actions, iconSha)
                }
            }
            MeshIpc.ACTION_NOTIF_REMOVED -> {
                val key = intent.getStringExtra(MeshIpc.EXTRA_NOTIF_KEY) ?: return START_STICKY
                engine.broadcastNotifRemoved(key)
            }
            MeshIpc.ACTION_NOTIF_ICON -> {
                val pkg = intent.getStringExtra(MeshIpc.EXTRA_APP_PKG).orEmpty()
                val iconPath = intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH)
                if (pkg.isNotEmpty() && !iconPath.isNullOrEmpty()) {
                    io.post { ensureIconBroadcast(pkg, iconPath) }
                }
            }
            MeshIpc.ACTION_NOTIF_ACTION -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val key = intent.getStringExtra(MeshIpc.EXTRA_NOTIF_KEY) ?: return START_STICKY
                val idx = intent.getIntExtra(MeshIpc.EXTRA_ACTION_INDEX, 0)
                val reply = intent.getStringExtra(MeshIpc.EXTRA_TEXT)
                engine.sendNotifAction(to, key, idx, reply)
                recordActivity("Alerts", if (reply != null) "Sent notification reply" else "Triggered notification action")
            }
            MeshIpc.ACTION_MIRROR_NOTIF_ACTION -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val key = intent.getStringExtra(MeshIpc.EXTRA_NOTIF_KEY) ?: return START_STICKY
                val idx = intent.getIntExtra(MeshIpc.EXTRA_ACTION_INDEX, 0)
                val notifId = intent.getIntExtra(MeshIpc.EXTRA_INDEX, 0)
                engine.sendNotifAction(to, key, idx, null)
                if (notifId != 0) mirror.cancel(notifId)
                recordActivity("Alerts", "Triggered notification action")
            }
            MeshIpc.ACTION_COPY_OTP -> {
                // Never log the OTP code (AGENTS.md §4).
                val otp = intent.getStringExtra(MeshIpc.EXTRA_OTP_CODE)
                val notifId = intent.getIntExtra(MeshIpc.EXTRA_INDEX, 0)
                if (!otp.isNullOrEmpty()) {
                    suppressSilentCapture()
                    clipboard.writeText(otp, sensitive = true)
                    Toast.makeText(this, "OTP copied to clipboard", Toast.LENGTH_SHORT).show()
                    recordActivity("Alerts", "Copied one-time code securely")
                }
                if (notifId != 0) mirror.cancel(notifId)
            }
            MeshIpc.ACTION_DISMISS_NOTIF -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID)
                val key = intent.getStringExtra(MeshIpc.EXTRA_NOTIF_KEY) ?: return START_STICKY
                val notifId = intent.getIntExtra(MeshIpc.EXTRA_INDEX, 0)
                mirroredNotifs.removeAll { it.key == key && (to.isNullOrEmpty() || it.fromId == to) }
                mirror.cancelByKey(key)
                if (notifId != 0) mirror.cancel(notifId)
                if (!to.isNullOrEmpty()) {
                    engine.sendNotifRemoved(to, key)
                }
                broadcastNotifs()
            }
            MeshIpc.ACTION_MIRROR_REPLY -> handleMirrorReply(intent)
            MeshIpc.ACTION_SCREEN_START_RESULT -> {
                val resultCode = intent.getIntExtra(MeshIpc.EXTRA_RESULT_CODE, Activity.RESULT_CANCELED)
                val projData = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(MeshIpc.EXTRA_PROJECTION_DATA, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(MeshIpc.EXTRA_PROJECTION_DATA)
                }
                if (resultCode == Activity.RESULT_OK && projData != null) {
                    startScreenSharing(resultCode, projData)
                }
            }
            MeshIpc.ACTION_SCREEN_STOP -> stopScreenSharing(notifyPeers = true)
            MeshIpc.ACTION_SCREEN_REQUEST -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                engine.sendScreenControl(to, "request_start", 1280, 720, ScreenCaptureManager.TARGET_FPS)
                recordActivity("Screen", "Requested screen from ${peerName(to)}")
            }
            MeshIpc.ACTION_SCREEN_STOP_VIEWING -> {
                val fromId = screenViewingFromId
                if (!fromId.isNullOrEmpty()) {
                    engine.sendScreenControl(fromId, "stop", 0, 0, 0)
                    recordActivity("Screen", "Stopped viewing ${peerName(fromId)}'s screen")
                }
                clearScreenViewer()
            }
            MeshIpc.ACTION_SCREEN_DISMISS_REQUEST -> {
                screenRequestFromId = null
                screenRequestFromName = null
                mirror.clearScreenRequest()
                broadcastScreenState()
            }
            MeshIpc.ACTION_HOTSPOT_TRIGGER -> {
                if (isPhone) {
                    hotspotStatus("Starting Wi-Fi Direct hotspot…")
                    hotspotHost.startHotspot(engine.listenPort()) { info, err ->
                        if (info != null) {
                            recordActivity("Mesh", "Wi-Fi Direct hotspot started")
                            broadcastHotspotInfo(info)
                            connectedPeers.keys.forEach { id -> engine.sendHotspotInfo(id, info) }
                        } else {
                            hotspotStatus(err ?: "Couldn't start hotspot")
                        }
                    }
                } else {
                    // Tablet asks the paired phone to start its hotspot: over the LAN if the
                    // phone is connected, otherwise wake it over Bluetooth (no Wi-Fi needed).
                    val onLan = connectedPeers.values.firstOrNull { it.platform == "android_phone" }
                    if (onLan != null) {
                        engine.sendHotspotCmd(onLan.deviceId, true)
                        hotspotStatus("Asked ${onLan.name} to start its hotspot…")
                        recordActivity("Mesh", "Requested hotspot from ${onLan.name}")
                    } else {
                        startBleHotspotWake()
                    }
                }
            }
            MeshIpc.ACTION_HOTSPOT_STOP -> {
                if (isPhone) {
                    hotspotHost.stop()
                    hotspotStatus("Idle")
                    recordActivity("Mesh", "Wi-Fi Direct hotspot stopped")
                } else {
                    hotspotJoiner?.leave()
                    connectedPeers.values
                        .firstOrNull { it.platform == "android_phone" }
                        ?.let { engine.sendHotspotCmd(it.deviceId, false) }
                    hotspotStatus("Idle")
                    recordActivity("Mesh", "Left hotspot session")
                }
            }
            MeshIpc.ACTION_SEND_RING -> {
                val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return START_STICKY
                val start = intent.getBooleanExtra(MeshIpc.EXTRA_RING_START, true)
                engine.sendRing(to, start)
                recordActivity("Devices", if (start) "Ringing ${peerName(to)}" else "Stopped ringing ${peerName(to)}")
            }
            MeshIpc.ACTION_STOP_RING -> {
                ringer.stop()
                ringingFrom = null
                mirror.clearRinging()
                recordActivity("Devices", "Silenced Find My Device alert")
                broadcastState()
            }
            MeshIpc.ACTION_PERMISSIONS_UPDATED -> {
                refreshPermissionGatedComponents()
                applyClipboardSyncPref()
                broadcastState()
            }
            MeshIpc.ACTION_UI_VISIBLE -> {
                uiVisible = true
                main.removeCallbacks(probeRunnable)
                mirror.clearSilentClipboardPrompt()
                if (currentPrefs.syncClipboard) {
                    // While MeshLink is on screen Android can show its one-time log-access prompt.
                    silent?.let { w ->
                        w.uiVisible = true
                        w.onUiVisible()
                    }
                }
                refreshPermissionGatedComponents()
                if (!currentPrefs.connectionsPaused) {
                    engine.networkChanged()
                }
                broadcastState()
                broadcastNotifs()
                broadcastScreenState()
                reBroadcastLastScreenFrame()
            }
            MeshIpc.ACTION_UI_HIDDEN -> {
                uiVisible = false
                silent?.uiVisible = false
                main.removeCallbacks(probeRunnable)
                if (currentPrefs.syncClipboard) {
                    main.postDelayed(probeRunnable, PROBE_DELAY_MS)
                }
            }
            MeshIpc.ACTION_QUERY_STATE -> {
                broadcastState()
                broadcastNotifs()
                broadcastScreenState()
                reBroadcastLastScreenFrame()
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        instance = null
        main.removeCallbacksAndMessages(null)
        screenCapture?.stop()
        screenCapture = null
        isScreenSharing = false
        unregisterClipboardListeners()
        networkCallback?.let {
            runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it) }
        }
        wakeGattServer?.stop()
        wakeClient?.cancel()
        hotspotJoiner?.leave()
        hotspotHost.stop()
        ringer.stop()
        dialWatch?.let { main.removeCallbacks(it) }
        callMonitor?.stop()
        callAudio?.stop()
        silent?.stop()
        nsd?.stop()
        engine.stop()
        transfers.release()
        ioThread.quitSafely()
        // `instance` is already null, so placed widgets switch to their "not running" state.
        HomeWidgets.refreshAll(this, force = false)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun applyPausedState(paused: Boolean, alreadyPersisted: Boolean = false) {
        if (!alreadyPersisted) {
            currentPrefs = currentPrefs.copy(connectionsPaused = paused)
            prefs.update(currentPrefs)
        }
        engine.setPaused(paused)
        if (paused) {
            nsd?.stop()
            nsd = null
            if (isScreenSharing) stopScreenSharing(notifyPeers = false)
            recordActivity("Mesh", "Mesh connections paused")
        } else {
            restartNsd()
            engine.networkChanged()
            recordActivity("Mesh", "Mesh connections resumed")
        }
        updateForegroundText()
        broadcastState()
    }

    private fun applyClipboardSyncPref() {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        if (currentPrefs.syncClipboard) {
            if (!clipListenerRegistered) {
                runCatching {
                    cm.addPrimaryClipChangedListener(clipListener)
                    clipListenerRegistered = true
                }
            }
            silent?.ensureRunning()
            main.removeCallbacks(probeRunnable)
            main.postDelayed(probeRunnable, PROBE_DELAY_MS)
            if (!screenshotRegistered) {
                screenshotObserver?.let {
                    if (runCatching { it.register() }.isSuccess) screenshotRegistered = true
                }
            }
        } else {
            unregisterClipboardListeners()
            silent?.stop()
            mirror.clearSilentClipboardPrompt()
        }
    }

    private fun unregisterClipboardListeners() {
        main.removeCallbacks(probeRunnable)
        if (clipListenerRegistered) {
            runCatching {
                (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                    .removePrimaryClipChangedListener(clipListener)
            }
            clipListenerRegistered = false
        }
        if (screenshotRegistered) {
            screenshotObserver?.unregister()
            screenshotRegistered = false
        }
    }

    /** Start or upgrade permission-gated components right after the user grants permissions. */
    private fun refreshPermissionGatedComponents() {
        if (!isPhone) return
        callMonitor?.start()
        callAudio?.refresh(force = true)
        if (connectedPeers.isEmpty() && !currentPrefs.connectionsPaused) {
            wakeGattServer?.startIfPermitted()
        }
    }

    // --- Tablet: Bluetooth wake -> phone Wi-Fi Direct group -> join -> dial ---------------------

    private fun hotspotStatus(text: String) {
        // The widget is visible on the home screen: never carry the passphrase onto it.
        hotspotStatusText = if ("Join manually" in text) {
            text.substringBefore(". Join manually") + ". Open MeshLink to join manually"
        } else {
            text
        }
        val ssid = hotspotSsid
        if (ssid == null || !text.contains(ssid)) hotspotSsid = null
        HomeWidgets.requestRefresh(this)
        sendBroadcast(Intent(MeshIpc.BROADCAST_HOTSPOT_INFO).apply {
            setPackage(packageName)
            putExtra(MeshIpc.EXTRA_HOTSPOT_STATUS, text)
        })
    }

    private fun startBleHotspotWake() {
        val phoneId = engine.pairedPhoneId()
        if (phoneId == null) {
            hotspotStatus("No paired phone — pair the phone first.")
            return
        }
        val client = wakeClient ?: WakeGattClient(this).also { wakeClient = it }
        hotspotStatus("Scanning Bluetooth for the phone…")
        recordActivity("Mesh", "Waking paired phone over BLE for hotspot")
        client.wake(
            signedCmd = { engine.signBleWakeCmd(phoneId) },
            onDone = { resp, error ->
                val info = resp?.let { engine.decryptBleHotspotResp(phoneId, it) }
                if (info == null) {
                    hotspotStatus(error ?: "Phone answered with an invalid hotspot reply")
                } else {
                    broadcastHotspotInfo(info)
                    hotspotStatus("Phone hotspot up: ${info.ssid}. Joining…")
                    val joiner = hotspotJoiner ?: HotspotJoiner(this).also { hotspotJoiner = it }
                    joiner.join(info.ssid, info.passphrase) { joined, reason ->
                        if (!joined) {
                            hotspotStatus("${reason ?: "Join failed"}. Join manually: ${info.ssid} / ${info.passphrase}")
                        } else {
                            hotspotStatus("Joined ${info.ssid}. Connecting to the phone…")
                            dialPhoneAfterJoin(phoneId, info.goIp, info.port.toInt(), 0)
                        }
                    }
                }
            },
        )
    }

    /** The group owner is reachable a moment after joining; nudge the engine a few times. */
    private fun dialPhoneAfterJoin(phoneId: String, ip: String, port: Int, attempt: Int) {
        if (connectedPeers.containsKey(phoneId) || attempt >= 10) return
        engine.peerDiscovered(phoneId, ip, port)
        main.postDelayed({ dialPhoneAfterJoin(phoneId, ip, port, attempt + 1) }, 3_000L)
    }

    // --- Local clipboard capture -------------------------------------------------------------

    private fun onSilentClipTrigger() {
        if (!currentPrefs.syncClipboard) return
        // Some OEM builds never give overlays focus; after two misses go straight to the
        // translucent activity (always focusable) instead of waiting for the overlay timeout.
        if (overlayMisses >= 2) {
            launchCaptureActivity()
            return
        }
        focusOverlay.captureOnce(
            onFocused = {
                overlayMisses = 0
                captureFocusedClipboard(explicit = false)
            },
            onNoFocus = {
                overlayMisses++
                launchCaptureActivity()
            },
        )
    }

    private fun launchCaptureActivity() {
        runCatching {
            startActivity(Intent(this, ClipCaptureActivity::class.java).apply {
                addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION or
                        Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS
                )
                putExtra(ClipCaptureActivity.EXTRA_SILENT, true)
            })
        }
    }

    /** Call only while a MeshLink window (overlay or activity) has input focus. */
    fun captureFocusedClipboard(explicit: Boolean) {
        if (!explicit && !currentPrefs.syncClipboard) return
        when (val c = clipboard.readPrimaryClip()) {
            is ClipboardBridge.Captured.Text -> handleLocalText(c.text, explicit)
            is ClipboardBridge.Captured.Image -> {
                val uri = c.uri
                io.post {
                    clipboard.loadImageBytes(uri)?.let { bytes ->
                        main.post { handleLocalImage(bytes, explicit) }
                    }
                }
            }
            null -> Unit
        }
    }

    private fun handleLocalText(text: String, explicit: Boolean) {
        if (!explicit && !currentPrefs.syncClipboard) return
        if (engine.sendClipText(text, explicit)) {
            recordHistory(HistItem(false, localLabel(), preview(text), text.take(MAX_HISTORY_TEXT), null))
            recordActivity("Clipboard", "Shared text clipboard")
        }
    }

    private fun handleLocalImage(bytes: ByteArray, explicit: Boolean) {
        if (!explicit && !currentPrefs.syncClipboard) return
        if (!explicit && isEchoOfRecentImage(bytes)) return
        if (engine.sendClipImage(bytes, explicit)) {
            rememberImage(bytes)
            io.post {
                val file = clipboard.cacheImageFile(bytes)
                main.post {
                    recordHistory(HistItem(true, localLabel(), "Image (${bytes.size / 1024} KB)", null, file.absolutePath))
                    recordActivity("Clipboard", "Shared image clipboard (${bytes.size / 1024} KB)")
                }
            }
        }
    }

    private fun imageDims(bytes: ByteArray): Pair<Int, Int>? {
        val o = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
        android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size, o)
        return if (o.outWidth > 0 && o.outHeight > 0) o.outWidth to o.outHeight else null
    }

    private fun rememberImage(bytes: ByteArray) {
        val (w, h) = imageDims(bytes) ?: return
        synchronized(recentImages) {
            recentImages.addFirst(RecentImage(w, h, bytes.size, SystemClock.elapsedRealtime()))
            while (recentImages.size > 8) recentImages.removeLast()
        }
    }

    /**
     * Samsung "Copy and paste between devices" (and similar OEM sync) re-delivers images that
     * MeshLink already moved, re-encoded by a byte or two, so the SHA-256 echo guard misses
     * them. Same pixel size and ±2 % byte size within 2 minutes = the same picture.
     */
    private fun isEchoOfRecentImage(bytes: ByteArray): Boolean {
        val (w, h) = imageDims(bytes) ?: return false
        val now = SystemClock.elapsedRealtime()
        return synchronized(recentImages) {
            recentImages.any {
                it.w == w && it.h == h && now - it.atMs < 120_000L &&
                    kotlin.math.abs(it.size - bytes.size) <= maxOf(64, it.size / 50)
            }
        }
    }

    /**
     * Copies history item [index] again and re-sends it. With [hash] (home-screen widget taps) the
     * item must still match what the widget showed; if history moved since, the matching item is
     * used, or nothing happens, so a stale tap never sends a different clip.
     */
    private fun recopy(index: Int, hash: Int? = null) {
        val items = history.toList()
        val item = if (hash == null) {
            items.getOrNull(index)
        } else {
            items.getOrNull(index)?.takeIf { clipHash(it) == hash } ?: items.firstOrNull { clipHash(it) == hash }
        } ?: return
        suppressSilentCapture()
        if (item.isImage && item.imagePath != null) {
            io.post {
                val f = File(item.imagePath)
                if (!f.exists()) return@post
                val bytes = f.readBytes()
                clipboard.writeImage(bytes)
                engine.sendClipImage(bytes, explicit = true)
            }
        } else if (item.text != null) {
            clipboard.writeText(item.text)
            engine.sendClipText(item.text, explicit = true)
        }
    }

    private fun suppressSilentCapture() {
        silent?.suppressUntilMs = SystemClock.elapsedRealtime() + SELF_WRITE_SUPPRESS_MS
    }

    private fun onSilentStatus(status: LogcatClipWatcher.Status) {
        if (currentPrefs.syncClipboard && status == LogcatClipWatcher.Status.NEEDS_CONSENT &&
            !uiVisible && silent?.consentMayBePending != true
        ) {
            mirror.showSilentClipboardPrompt()
        } else if (status == LogcatClipWatcher.Status.ACTIVE) {
            mirror.clearSilentClipboardPrompt()
        }
        broadcastState()
    }

    // --- Network ------------------------------------------------------------------------------

    private fun registerNetworkCallback() {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        val cb = object : ConnectivityManager.NetworkCallback() {
            private var current: Network? = null

            override fun onAvailable(network: Network) {
                val previous = current
                current = network
                // The first callback just reports the network we started on.
                if (previous == null || previous == network) return
                main.postDelayed({
                    if (!currentPrefs.connectionsPaused) {
                        engine.networkChanged()
                        restartNsd()
                    }
                }, 1500L)
            }
        }
        if (runCatching { cm.registerDefaultNetworkCallback(cb) }.isSuccess) {
            networkCallback = cb
        }
    }

    private fun restartNsd() {
        if (listenPort == 0 || currentPrefs.connectionsPaused) return
        val localId = engine.localDeviceId()
        if (localId.isEmpty()) {
            // Never advertise without our DeviceId: peers could not recognise (or dial) us.
            main.postDelayed({ restartNsd() }, 500L)
            return
        }
        val capsHex = if (isPhone) "3ff" else "3e3"
        nsd?.stop()
        nsd = NsdDiscovery(this, localId, capsHex) { peerId, ip, peerPort ->
            if (!currentPrefs.connectionsPaused) {
                engine.peerDiscovered(peerId, ip, peerPort)
            }
        }.also { it.start(listenPort) }
    }

    // --- EngineCallback (invoked from the Rust engine thread) ---------------------------------

    override fun onListening(port: UShort) {
        main.post {
            listenPort = port.toInt()
            if (!currentPrefs.connectionsPaused) {
                restartNsd()
            }
            broadcastState()
        }
    }

    override fun onPeerConnected(peer: FfiPeer) {
        connectedPeers[peer.deviceId] = peer
        // Reset sent-icon set and proactively push cached app icons so Desktop/Tablet see them right away.
        synchronized(iconLock) { iconSentThisSession.clear() }
        engine.persistPeers()
        if (isPhone) callAudio?.refresh(force = true)
        if (isPhone && currentPrefs.mirrorNotifications) {
            io.post { pushCachedIconsToPeers() }
        }
        // Disable BLE advertising while on-LAN with peers (ARCHITECTURE_PLAN.md §5.2).
        main.post {
            wakeGattServer?.stop()
            recordActivity("Devices", "Connected to ${peer.name}")
            broadcastState()
            updateForegroundText()
            if (!isPhone && peer.platform == "android_phone") {
                syncPhoneDirectory()
            }
        }
    }

    override fun onPeerDisconnected(deviceId: String) {
        val name = peerName(deviceId)
        connectedPeers.remove(deviceId)
        main.post {
            if (screenViewingFromId == deviceId) {
                clearScreenViewer()
            }
            if (screenRequestFromId == deviceId) {
                screenRequestFromId = null
                screenRequestFromName = null
                mirror.clearScreenRequest()
                broadcastScreenState()
            }
            if (isScreenSharing && connectedPeers.isEmpty()) {
                stopScreenSharing(notifyPeers = false)
            }
            if (isPhone && connectedPeers.isEmpty() && !currentPrefs.connectionsPaused) {
                wakeGattServer?.startIfPermitted()
            }
            recordActivity("Devices", "Disconnected from $name")
            broadcastState()
            updateForegroundText()
        }
    }

    override fun onPaired(deviceId: String, name: String, platform: String, pairKey: ByteArray) {
        engine.persistPeers()
        main.post {
            recordActivity("Devices", "Paired with $name")
            broadcastState()
        }
    }

    override fun onPeerRemoved(deviceId: String) {
        val name = peerName(deviceId)
        connectedPeers.remove(deviceId)
        engine.persistPeers()
        main.post {
            cleanupRemovedPeer(deviceId, name)
        }
    }

    private fun cleanupRemovedPeer(deviceId: String, name: String) {
        if (screenViewingFromId == deviceId) clearScreenViewer()
        if (screenRequestFromId == deviceId) {
            screenRequestFromId = null
            screenRequestFromName = null
            mirror.clearScreenRequest()
            broadcastScreenState()
        }
        val removedNotifs = mirroredNotifs.filter { it.fromId == deviceId }
        if (removedNotifs.isNotEmpty()) {
            removedNotifs.forEach { mirror.cancelByKey(it.key) }
            mirroredNotifs.removeAll { it.fromId == deviceId }
            broadcastNotifs()
        }
        if (isPhone && connectedPeers.isEmpty() && !currentPrefs.connectionsPaused) {
            wakeGattServer?.startIfPermitted()
        }
        recordActivity("Devices", "Removed paired device $name")
        broadcastState()
        updateForegroundText()
    }

    override fun onClipText(fromId: String, fromName: String, text: String) {
        if (!currentPrefs.syncClipboard) return
        main.post {
            suppressSilentCapture()
            clipboard.writeText(text)
            recordHistory(HistItem(false, fromName, preview(text), text.take(MAX_HISTORY_TEXT), null))
            recordActivity("Clipboard", "Received text clipboard from $fromName")
        }
    }

    override fun onClipImage(
        fromId: String,
        fromName: String,
        width: UInt,
        height: UInt,
        pngBytes: ByteArray,
    ) {
        if (!currentPrefs.syncClipboard) return
        io.post {
            suppressSilentCapture()
            rememberImage(pngBytes)
            val file = clipboard.writeImage(pngBytes)
            val dims = if (width > 0u && height > 0u) " ${width}x$height" else ""
            main.post {
                recordHistory(HistItem(true, fromName, "Image$dims", null, file.absolutePath))
                recordActivity("Clipboard", "Received image clipboard from $fromName")
            }
        }
    }

    override fun onCallEvent(
        fromId: String,
        callId: UInt,
        state: String,
        number: String?,
        contactName: String?,
    ) {
        val id = callId.toInt()
        main.post {
            val ownedHere = answeredHereCallId == id || (activeCallState == "dialing" && activeCallFromId == fromId)
            val fromName = peerName(fromId)
            activeCallFromId = fromId
            activeCallId = id
            activeCallState = state
            activeCallNumber = number
            activeCallContactName = contactName

            when (state) {
                "ringing" -> {
                    answeredHereCallId = null
                    activeCallSpeakerOn = false
                    activeCallMuted = false
                    mirror.showCall(fromId, fromName, id, contactName ?: number ?: "Unknown caller")
                    recordActivity("Calls", "Incoming call via $fromName")
                }
                // Picked up: only switch to Connected ("offhook") once Phone confirms OffHook!
                "offhook" -> {
                    if (ownedHere) {
                        answeredHereCallId = id
                        mirror.showInCall(fromId, fromName, id)
                        recordActivity("Calls", "Call connected via $fromName")
                    } else {
                        activeCallSpeakerOn = false
                        activeCallMuted = false
                        mirror.clearCall()
                    }
                }
                else -> {
                    answeredHereCallId = null
                    activeCallSpeakerOn = false
                    activeCallMuted = false
                    mirror.clearCall()
                    recordActivity("Calls", "Call ended on $fromName")
                }
            }
            sendCallBroadcast(
                fromId = fromId,
                callId = id,
                state = state,
                number = number,
                contactName = contactName,
                ownedHere = ownedHere,
            )
        }
    }

    private fun sendCallBroadcast(
        fromId: String,
        callId: Int,
        state: String,
        number: String?,
        contactName: String?,
        ownedHere: Boolean,
    ) {
        sendBroadcast(Intent(MeshIpc.BROADCAST_CALL_ALERT).apply {
            setPackage(packageName)
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_CALL_ID, callId)
            putExtra(MeshIpc.EXTRA_CALL_STATE, state)
            putExtra(MeshIpc.EXTRA_PHONE_NUMBER, number)
            putExtra(MeshIpc.EXTRA_CONTACT_NAME, contactName)
            putExtra(MeshIpc.EXTRA_CALL_OWNED_HERE, ownedHere)
            putExtra(MeshIpc.EXTRA_CALL_SPEAKER, activeCallSpeakerOn)
            putExtra(MeshIpc.EXTRA_CALL_MUTED, activeCallMuted)
        })
    }

    /**
     * Phone: the device that dials or answers owns the call. While it rings, the first answer or
     * decline wins; once answered or dialing, only the owner can hang up or toggle speaker/mute,
     * so no other device can interfere with someone else's call.
     */
    override fun onCallCommand(fromId: String, callId: UInt, action: String, smsText: String?) {
        if (!isPhone) return
        main.post {
            val monitor = callMonitor ?: return@post
            // Audio-route intents are harmless hints (they never answer, end or reroute a call by
            // themselves) and arrive before a call exists (callId 0 ahead of a dial), so they skip
            // the ownership checks below.
            if (action == "prefer_bluetooth" || action == "bluetooth_on") {
                callController.handleCommand(action, null, null, remoteOrigin = true)
                callAudio?.refresh(force = true)
                return@post
            }
            val owner = callOwner
            // Accept callId == 0 from the owning device while an outgoing dial is still setting up.
            val idMatches = callId.toInt() == monitor.callId || (callId == 0u && owner == fromId)
            if (!idMatches) {
                Log.i(TAG, "callCmd action=$action ignored: call id ${callId} != ${monitor.callId}")
                return@post
            }
            val state = monitor.currentState
            val allowed = when (action) {
                "answer" -> state == "ringing" && owner == null
                "decline", "decline_sms", "silence" ->
                    (state == "ringing" && owner == null) ||
                        ((state == "offhook" || state == "idle") && owner == fromId)
                "hangup" -> (state == "offhook" || state == "idle") && owner == fromId
                "speaker_on", "speaker_off", "mute_on", "mute_off" ->
                    (state == "offhook" || state == "idle") && owner == fromId
                else -> false
            }
            Log.i(
                TAG,
                "callCmd action=$action idMatch=$idMatches state=$state " +
                    "owner=${if (owner == null) "none" else if (owner == fromId) "sender" else "other"} allowed=$allowed",
            )
            if (!allowed) return@post
            // Claim ownership before acting so a competing answer is refused while the system
            // call app is still picking up; release it again if the answer did not go through.
            if (action == "answer") {
                callOwner = fromId
                activeCallSpeakerOn = !callController.isExternalAudioActive() &&
                    !callController.isBluetoothPreferred()
                activeCallMuted = false
            }
            val effective = if (state == "offhook" && action == "decline") "hangup" else action
            val ok = callController.handleCommand(
                effective,
                monitor.currentNumber,
                smsText,
                remoteOrigin = true,
            )
            if (effective == "hangup" || effective == "decline") {
                monitor.cancelUnstartedCall(monitor.callId)
            }
            if (!ok && action == "answer") {
                callOwner = null
                activeCallSpeakerOn = false
            } else if (ok) {
                when (effective) {
                    "speaker_on" -> activeCallSpeakerOn = true
                    "speaker_off" -> activeCallSpeakerOn = false
                    "mute_on" -> activeCallMuted = true
                    "mute_off" -> activeCallMuted = false
                }
                if (effective in setOf("speaker_on", "speaker_off", "mute_on", "mute_off")) {
                    sendCallBroadcast(
                        fromId = engine.localDeviceId(),
                        callId = activeCallId,
                        state = activeCallState,
                        number = activeCallNumber,
                        contactName = activeCallContactName,
                        ownedHere = true,
                    )
                }
            }
        }
    }

    override fun onDialCommand(fromId: String, number: String, simSlot: UByte?) {
        if (!isPhone) return
        main.post {
            recordActivity("Calls", "Hands-free dial requested by ${peerName(fromId)}")
            val seededId = callMonitor?.seedOutgoingCall(number) ?: activeCallId
            activeCallId = seededId
            callOwner = fromId
            activeCallSpeakerOn = !callController.isExternalAudioActive() &&
                !callController.isBluetoothPreferred()
            activeCallMuted = false
            if (!callController.placeCall(number, remoteHandsFree = true)) {
                callMonitor?.cancelUnstartedCall(seededId)
                callOwner = null
                activeCallSpeakerOn = false
            } else {
                watchDial(seededId)
            }
        }
    }

    /** A dial the network drops at once never reports a state change: end it after a while. */
    private fun watchDial(callId: Int) {
        dialWatch?.let { main.removeCallbacks(it) }
        val task = Runnable {
            dialWatch = null
            callMonitor?.cancelUnstartedCall(callId)
        }
        dialWatch = task
        main.postDelayed(task, DIAL_START_TIMEOUT_MS)
    }

    override fun onContactsReq(fromId: String, offset: UInt, limit: UShort) {
        if (!isPhone) return
        io.post {
            val (page, more) = directory.readContactsPage(offset.toInt(), limit.toInt())
            engine.sendContactsResp(fromId, offset.toInt(), page, more)
        }
    }

    override fun onContactsResp(
        fromId: String,
        offset: UInt,
        contacts: List<FfiContact>,
        more: Boolean,
    ) {
        main.post {
            if (offset == 0u) cachedContacts.clear()
            cachedContacts.addAll(contacts)
            if (more && contacts.isNotEmpty() && cachedContacts.size < 4000) {
                engine.requestContacts(fromId, offset.toInt() + contacts.size, 200)
            } else {
                broadcastPhoneData()
            }
        }
    }

    override fun onCallLogReq(fromId: String, beforeUnixMs: ULong?, limit: UShort) {
        if (!isPhone) return
        io.post {
            val (entries, more) = directory.readCallLog(beforeUnixMs?.toLong(), limit.toInt())
            engine.sendCallLogResp(fromId, entries, more)
        }
    }

    override fun onCallLogResp(fromId: String, entries: List<FfiCallLogEntry>, more: Boolean) {
        main.post {
            cachedCallLog.clear()
            cachedCallLog.addAll(entries)
            broadcastPhoneData()
        }
    }

    private fun syncPhoneDirectory() {
        if (isPhone) {
            io.post {
                val allContacts = ArrayList<FfiContact>()
                var offset = 0
                while (allContacts.size < 4000) {
                    val (page, more) = directory.readContactsPage(offset, 200)
                    allContacts.addAll(page)
                    if (!more || page.isEmpty()) break
                    offset += page.size
                }
                val (log, _) = directory.readCallLog(null, 50)
                main.post {
                    cachedContacts.clear()
                    cachedContacts.addAll(allContacts)
                    cachedCallLog.clear()
                    cachedCallLog.addAll(log)
                    broadcastPhoneData()
                }
            }
        } else {
            val phone = connectedPeers.values.firstOrNull { it.platform == "android_phone" }
            if (phone != null) {
                cachedContacts.clear()
                cachedCallLog.clear()
                engine.requestContacts(phone.deviceId, 0, 200)
                engine.requestCallLog(phone.deviceId, null, 50)
            } else {
                broadcastPhoneData()
            }
        }
    }

    private fun cleanPipe(s: String) = s.replace('|', ' ').replace('\n', ' ').replace('\r', ' ')

    private fun broadcastPhoneData() {
        HomeWidgets.requestRefresh(this)
        val contactsSnap = cachedContacts.map { c ->
            "${cleanPipe(c.name)}|${cleanPipe(c.number)}|${cleanPipe(c.label.orEmpty())}"
        }
        val logSnap = cachedCallLog.map { e ->
            "${cleanPipe(e.contactName.orEmpty())}|${cleanPipe(e.number)}|${e.kind}|${e.durationS}"
        }
        // Write to an atomic cache file instead of Binder StringArrayList extras so large
        // contact books (up to 4,000 entries) can never trigger TransactionTooLargeException.
        io.post {
            val target = MeshIpc.phoneDataFile(cacheDir)
            val body = buildString {
                for (line in contactsSnap) {
                    append(line)
                    append('\n')
                }
                append(PHONE_DATA_SEPARATOR)
                append('\n')
                for (line in logSnap) {
                    append(line)
                    append('\n')
                }
            }
            if (!writeBytesAtomically(target, body.toByteArray(Charsets.UTF_8))) return@post
            val path = target.absolutePath
            main.post {
                runCatching {
                    sendBroadcast(Intent(MeshIpc.BROADCAST_PHONE_DATA).apply {
                        setPackage(packageName)
                        putExtra(MeshIpc.EXTRA_FILE_PATH, path)
                    })
                }
            }
        }
    }

    override fun onSmsEvent(
        fromId: String,
        threadId: ULong,
        address: String,
        body: String,
        contactName: String?,
    ) {
        val fromName = peerName(fromId)
        main.post {
            if (currentPrefs.mirrorNotifications) {
                mirror.showMessage(fromId, fromName, "sms", "sms:$address", 0, contactName ?: address, body, address)
            }
            recentSms.addFirst(HomeSms(contactName ?: address, body.take(MAX_WIDGET_SMS_CHARS), System.currentTimeMillis()))
            while (recentSms.size > MAX_WIDGET_SMS) recentSms.removeLast()
            recordActivity("Calls", "Received SMS alert via $fromName")
        }
        sendBroadcast(Intent(MeshIpc.BROADCAST_SMS_ALERT).apply {
            setPackage(packageName)
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_FROM_NAME, fromName)
            putExtra(MeshIpc.EXTRA_THREAD_ID, threadId.toLong())
            putExtra(MeshIpc.EXTRA_PHONE_NUMBER, address)
            putExtra(MeshIpc.EXTRA_SMS_BODY, body)
            putExtra(MeshIpc.EXTRA_CONTACT_NAME, contactName)
        })
    }

    override fun onSmsSend(
        fromId: String,
        requestId: UInt,
        address: String,
        body: String,
        simSlot: UByte?,
    ) {
        if (isPhone) {
            smsBridge.sendSms(address, body, simSlot?.toInt())
            main.post { recordActivity("Calls", "Sent SMS requested by ${peerName(fromId)}") }
        }
    }

    override fun onFsListReq(fromId: String, requestId: UInt, path: String, offset: UInt, limit: UShort) {
        if (!currentPrefs.shareFiles) {
            engine.sendFsListResp(fromId, requestId, emptyList(), false, FS_OFF)
            return
        }
        io.post {
            val page = sharedFiles.list(
                path, offset.coerceAtMost(Int.MAX_VALUE.toUInt()).toInt(), limit.toInt(),
            )
            engine.sendFsListResp(fromId, requestId, page.entries, page.more, page.error)
            if (path.isEmpty() && offset == 0u) {
                main.post { recordActivity("Files", "${peerName(fromId)} opened your shared files") }
            }
        }
    }

    override fun onFsGet(fromId: String, requestId: UInt, path: String) {
        io.post {
            val opened = if (currentPrefs.shareFiles) sharedFiles.open(path) else null
            if (opened == null) {
                engine.sendFsListResp(fromId, requestId, emptyList(), false, "That file isn't shared.")
            } else {
                sendFileFd(fromId, opened.first.detachFd(), opened.second)
            }
        }
    }

    override fun onFsThumbReq(fromId: String, path: String) {
        io.post {
            val png = if (currentPrefs.shareFiles) sharedFiles.thumb(path) else ByteArray(0)
            engine.sendFsThumb(fromId, path, png)
        }
    }

    override fun onFsListResp(
        fromId: String,
        requestId: UInt,
        entries: List<uniffi.meshlink_ffi.FfiFsEntry>,
        more: Boolean,
        error: String?,
    ) {
        io.post {
            val arr = org.json.JSONArray()
            entries.forEach { e ->
                arr.put(JSONObject().apply {
                    put("path", e.path)
                    put("name", e.name)
                    put("dir", e.isDir)
                    put("size", e.size.toLong())
                    put("modified", e.modifiedUnixMs.toLong())
                })
            }
            // Names can exceed Binder's size limit: hand the page over as a file.
            val file = java.io.File(cacheDir, "fs_list_${requestId}.json")
            if (!writeBytesAtomically(file, arr.toString().toByteArray())) return@post
            sendBroadcast(Intent(MeshIpc.BROADCAST_FS_LIST).apply {
                setPackage(packageName)
                putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
                putExtra(MeshIpc.EXTRA_FS_REQUEST, requestId.toInt())
                putExtra(MeshIpc.EXTRA_FILE_PATH, file.absolutePath)
                putExtra(MeshIpc.EXTRA_FS_MORE, more)
                putExtra(MeshIpc.EXTRA_FS_ERROR, error)
            })
            io.postDelayed({ file.delete() }, 30_000L)
        }
    }

    override fun onSmsThreadsReq(fromId: String, offset: UInt, limit: UShort) {
        if (!isPhone) return
        io.post {
            val (threads, more) = smsHistory.readThreads(offset.toInt(), limit.toInt())
            engine.sendSmsThreadsResp(fromId, threads, more)
            if (offset == 0u) {
                main.post { recordActivity("Messages", "Shared conversations with ${peerName(fromId)}") }
            }
        }
    }

    override fun onSmsMsgsReq(fromId: String, threadId: ULong, beforeUnixMs: ULong?, limit: UShort) {
        if (!isPhone) return
        io.post {
            val (messages, more) = smsHistory.readMessages(
                threadId.toLong(),
                beforeUnixMs?.toLong(),
                limit.toInt(),
            )
            engine.sendSmsMsgsResp(fromId, threadId, messages, more)
        }
    }

    override fun onNotifPost(
        fromId: String,
        key: String,
        appPackage: String,
        appName: String,
        title: String,
        text: String,
        actions: List<FfiNotifAction>,
        iconSha256: ByteArray?,
    ) {
        val actPairs = actions.map { it.title to it.isReply }
        val otp = OtpExtractor.extract(title, text)
        val iconPath = resolveIconPath(fromId, appPackage)
        val (fromName, fromPlatform) = resolvePeerMeta(fromId)
        val item = MirroredNotif(
            fromId = fromId,
            fromName = fromName,
            fromPlatform = fromPlatform,
            key = key,
            appPackage = appPackage,
            appName = appName,
            title = title,
            body = text,
            timestampMs = System.currentTimeMillis(),
            actions = actPairs,
            otp = otp,
            iconPath = iconPath,
        )
        main.post {
            mirroredNotifs.removeAll { it.fromId == fromId && it.key == key }
            mirroredNotifs.addFirst(item)
            while (mirroredNotifs.size > MAX_MIRRORED_NOTIFS) {
                mirroredNotifs.removeLast()
            }
            if (currentPrefs.mirrorNotifications) {
                mirror.showMirroredNotification(
                    fromId = fromId,
                    fromName = fromName,
                    key = key,
                    appName = appName,
                    title = title,
                    text = text,
                    actions = actPairs,
                    otp = otp,
                    iconPath = iconPath,
                )
            }
            val safeApp = appName.ifBlank { "App" }
            recordActivity("Alerts", "Notification from $safeApp via $fromName")
            broadcastNotifs()
        }
    }

    override fun onNotifRemoved(fromId: String, key: String) {
        main.post {
            if (isPhone) {
                MeshNotificationListener.instance?.dismissNotification(key)
            }
            val removed = mirroredNotifs.removeAll { it.fromId == fromId && it.key == key }
            mirror.cancelByKey(key)
            if (removed) {
                broadcastNotifs()
            }
        }
    }

    override fun onNotifIcon(
        fromId: String,
        appPackage: String,
        sha256: ByteArray,
        pngBytes: ByteArray,
    ) {
        if (appPackage.isEmpty() || pngBytes.isEmpty() || pngBytes.size > MAX_ICON_BYTES) return
        io.post {
            val outFile = MeshIpc.notifIconFile(cacheDir, appPackage, fromId)
            if (!writeBytesAtomically(outFile, pngBytes)) return@post
            trimIconCacheDir(outFile.parentFile)
            synchronized(iconLock) {
                iconShaCache["$fromId/$appPackage"] = sha256
            }
            val path = outFile.absolutePath
            main.post {
                var updated = false
                for (i in mirroredNotifs.indices) {
                    val cur = mirroredNotifs[i]
                    if (cur.fromId == fromId && cur.appPackage == appPackage && cur.iconPath != path) {
                        val next = cur.copy(iconPath = path)
                        mirroredNotifs[i] = next
                        updated = true
                        if (currentPrefs.mirrorNotifications) {
                            mirror.showMirroredNotification(
                                fromId = next.fromId,
                                fromName = next.fromName,
                                key = next.key,
                                appName = next.appName,
                                title = next.title,
                                text = next.body,
                                actions = next.actions,
                                otp = next.otp,
                                iconPath = next.iconPath,
                                onlyAlertOnce = true,
                            )
                        }
                    }
                }
                if (updated) {
                    broadcastNotifs()
                }
            }
        }
    }

    override fun onNotifAction(fromId: String, key: String, actionIndex: UByte, reply: String?) {
        if (isPhone) {
            main.post {
                MeshNotificationListener.instance?.replyToNotification(key, actionIndex.toInt(), reply)
                recordActivity("Alerts", "Executed notification action from ${peerName(fromId)}")
            }
        }
    }

    override fun onScreenControl(
        fromId: String,
        action: String,
        width: UShort,
        height: UShort,
        fps: UByte,
    ) {
        main.post {
            when (action) {
                "request_start" -> {
                    val name = peerName(fromId)
                    screenRequestFromId = fromId
                    screenRequestFromName = name
                    mirror.showScreenRequest(name)
                    recordActivity("Screen", "$name requested to view your screen")
                    broadcastScreenState()
                }
                "start_offer" -> {
                    val name = peerName(fromId)
                    screenViewingFromId = fromId
                    screenViewingFromName = name
                    recordActivity("Screen", "Viewing $name's screen")
                    broadcastScreenState()
                }
                "stop" -> {
                    if (screenViewingFromId == fromId) {
                        clearScreenViewer()
                    }
                    if (screenRequestFromId == fromId) {
                        screenRequestFromId = null
                        screenRequestFromName = null
                        mirror.clearScreenRequest()
                        broadcastScreenState()
                    }
                }
            }
        }
    }

    override fun onScreenFrame(
        fromId: String,
        seq: UInt,
        width: UShort,
        height: UShort,
        format: String,
        data: ByteArray,
    ) {
        if (data.isEmpty()) return
        val next = PendingScreenFrame(fromId, seq.toInt(), width.toInt(), height.toInt(), data)
        val prev = pendingScreenFrame.getAndSet(next)
        if (prev == null) {
            io.post { drainPendingScreenFrames() }
        }
    }

    override fun onHotspotCmd(fromId: String, start: Boolean, mode: String) {
        if (!isPhone) return
        main.post {
            if (start) {
                hotspotStatus("Starting Wi-Fi Direct hotspot…")
                hotspotHost.startHotspot(engine.listenPort()) { info, err ->
                    if (info != null) {
                        engine.sendHotspotInfo(fromId, info)
                        broadcastHotspotInfo(info)
                        recordActivity("Mesh", "Started hotspot for ${peerName(fromId)}")
                    } else {
                        hotspotStatus(err ?: "Couldn't start hotspot")
                    }
                }
            } else {
                hotspotHost.stop()
                hotspotStatus("Idle")
                recordActivity("Mesh", "Stopped hotspot")
            }
        }
    }

    override fun onHotspotInfo(fromId: String, info: FfiHotspotInfo) {
        broadcastHotspotInfo(info)
    }

    override fun onRing(fromId: String, start: Boolean) {
        main.post {
            if (start) {
                val from = peerName(fromId)
                ringingFrom = from
                ringer.start(playSound = currentPrefs.playRingSound)
                mirror.showRinging(from)
                recordActivity("Devices", "Find My Device ring triggered by $from")
            } else {
                ringer.stop()
                ringingFrom = null
                mirror.clearRinging()
            }
            broadcastState()
        }
    }

    // --- File transfer callbacks ---------------------------------------------------------------

    /** From [dev.meshlink.clip.SendFilesActivity] (same process). Takes ownership of [fd]. */
    fun sendFileFd(toDeviceId: String?, fd: Int, name: String): Boolean {
        val ok = engine.sendFileFd(toDeviceId, fd, name)
        if (ok) {
            main.post {
                val targetName = toDeviceId?.let { peerName(it) } ?: "connected devices"
                recordActivity("Files", "Queued $name for $targetName")
            }
        }
        return ok
    }

    private fun peerName(id: String): String {
        connectedPeers[id]?.name?.let { return it }
        engine.pairedPeers().firstOrNull { it.deviceId == id }?.name?.let { return it }
        return "Paired device"
    }

    private fun resolvePeerMeta(id: String): Pair<String, String> {
        connectedPeers[id]?.let { return it.name to it.platform }
        engine.pairedPeers().firstOrNull { it.deviceId == id }?.let { return it.name to it.platform }
        return "Paired device" to "unknown"
    }

    override fun onFileIncoming(fromId: String, fileId: ULong, name: String, size: ULong) {
        transfers.onProgress(fromId, fileId, name, 0UL, size, incoming = true)
        main.post {
            upsertTransfer(
                key = "$fromId/$fileId/in",
                peerId = fromId,
                name = name,
                done = 0L,
                total = size.toLong(),
                incoming = true,
                state = "active",
                reason = null,
                forceBroadcast = true,
            )
            recordActivity("Files", "Receiving $name from ${peerName(fromId)}")
        }
    }

    override fun onFileProgress(
        peerId: String,
        fileId: ULong,
        name: String,
        done: ULong,
        total: ULong,
        incoming: Boolean,
    ) {
        transfers.onProgress(peerId, fileId, name, done, total, incoming)
        val dir = if (incoming) "in" else "out"
        main.post {
            upsertTransfer(
                key = "$peerId/$fileId/$dir",
                peerId = peerId,
                name = name,
                done = done.toLong(),
                total = total.toLong(),
                incoming = incoming,
                state = "active",
                reason = null,
                forceBroadcast = false,
            )
        }
    }

    override fun onFileReceived(fromId: String, fileId: ULong, name: String, path: String, size: ULong) {
        transfers.onFinished(fromId, fileId, incoming = true)
        val from = peerName(fromId)
        io.post { transfers.publishReceived(path, from) }
        main.post {
            upsertTransfer(
                key = "$fromId/$fileId/in",
                peerId = fromId,
                name = name,
                done = size.toLong(),
                total = size.toLong(),
                incoming = true,
                state = "done",
                reason = "Saved to Downloads/MeshLink",
                forceBroadcast = true,
            )
            recordActivity("Files", "Received $name from $from")
        }
    }

    override fun onFileFailed(fromId: String, fileId: ULong, name: String, reason: String) {
        transfers.onFinished(fromId, fileId, incoming = true)
        transfers.notifyFailure("Couldn't receive $name", reason)
        main.post {
            upsertTransfer(
                key = "$fromId/$fileId/in",
                peerId = fromId,
                name = name,
                done = 0L,
                total = 0L,
                incoming = true,
                state = "failed",
                reason = reason,
                forceBroadcast = true,
            )
            recordActivity("Files", "Failed to receive $name")
        }
    }

    override fun onFileSent(toId: String, fileId: ULong, name: String, ok: Boolean, reason: String?) {
        transfers.onFinished(toId, fileId, incoming = false)
        if (!ok) transfers.notifyFailure("Couldn't send $name", reason ?: "refused")
        main.post {
            val prev = transferHistory.firstOrNull { it.key == "$toId/$fileId/out" }
            val total = prev?.total ?: 0L
            upsertTransfer(
                key = "$toId/$fileId/out",
                peerId = toId,
                name = name,
                done = if (ok) total else (prev?.done ?: 0L),
                total = total,
                incoming = false,
                state = if (ok) "done" else "failed",
                reason = if (ok) null else (reason ?: "refused"),
                forceBroadcast = true,
            )
            recordActivity(
                "Files",
                if (ok) "Sent $name to ${peerName(toId)}" else "Failed sending $name"
            )
        }
    }

    private fun upsertTransfer(
        key: String,
        peerId: String,
        name: String,
        done: Long,
        total: Long,
        incoming: Boolean,
        state: String,
        reason: String?,
        forceBroadcast: Boolean,
    ) {
        val record = TransferRecord(
            key = key,
            peerId = peerId,
            peerName = peerName(peerId),
            name = name,
            done = done,
            total = total,
            incoming = incoming,
            state = state,
            reason = reason,
            timestampMs = System.currentTimeMillis(),
        )
        transferHistory.removeAll { it.key == key }
        transferHistory.addFirst(record)
        while (transferHistory.size > MAX_TRANSFER_HISTORY) {
            transferHistory.removeLast()
        }
        val now = SystemClock.elapsedRealtime()
        if (forceBroadcast || now - lastTransferBroadcastMs >= 500L) {
            lastTransferBroadcastMs = now
            broadcastState()
        }
    }

    // --- Mirrored notification replies -------------------------------------------------------

    private fun handleMirrorReply(intent: Intent) {
        val to = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) ?: return
        val reply = RemoteInput.getResultsFromIntent(intent)
            ?.getCharSequence(MeshIpc.REMOTE_INPUT_KEY)?.toString()?.trim()
        val notifId = intent.getIntExtra(MeshIpc.EXTRA_INDEX, 0)
        if (!reply.isNullOrEmpty()) {
            when (intent.getStringExtra(MeshIpc.EXTRA_MIRROR_KIND)) {
                "sms" -> intent.getStringExtra(MeshIpc.EXTRA_PHONE_NUMBER)?.let { addr ->
                    engine.sendSmsCommand(to, addr, reply)
                    recordActivity("Calls", "Replied to SMS via notification")
                }
                else -> intent.getStringExtra(MeshIpc.EXTRA_NOTIF_KEY)?.let { key ->
                    engine.sendNotifAction(to, key, intent.getIntExtra(MeshIpc.EXTRA_ACTION_INDEX, 0), reply)
                    recordActivity("Alerts", "Replied to mirrored notification")
                }
            }
        }
        // Must update/cancel a RemoteInput notification or it keeps spinning.
        mirror.cancel(notifId)
    }

    // --- Notification icon cache & Screen sharing ---------------------------------------------

    private fun resolveIconPath(fromId: String, appPackage: String): String? {
        if (appPackage.isEmpty()) return null
        val scoped = MeshIpc.notifIconFile(cacheDir, appPackage, fromId)
        if (scoped.exists()) return scoped.absolutePath
        val shared = MeshIpc.notifIconFile(cacheDir, appPackage)
        return if (shared.exists()) shared.absolutePath else null
    }

    private fun pushCachedIconsToPeers() {
        val entries = MeshNotificationListener.instance?.cachedIconSnapshot().orEmpty()
        for ((pkg, path) in entries) {
            ensureIconBroadcast(pkg, path)
        }
    }

    private fun ensureIconBroadcast(pkg: String, iconPath: String?): ByteArray? {
        if (pkg.isEmpty()) return null
        val alreadySent = synchronized(iconLock) { pkg in iconSentThisSession }
        if (alreadySent) {
            return synchronized(iconLock) { iconShaCache[pkg] }
        }
        val file = iconPath?.let { File(it) } ?: MeshIpc.notifIconFile(cacheDir, pkg)
        if (file.exists() && file.length() in 1L..MAX_ICON_BYTES.toLong()) {
            val bytes = runCatching { file.readBytes() }.getOrNull()
            if (bytes != null && bytes.size in 1..MAX_ICON_BYTES) {
                val sha = engine.broadcastNotifIcon(pkg, bytes)
                if (sha != null && sha.size == 32) {
                    synchronized(iconLock) {
                        iconShaCache[pkg] = sha
                        iconSentThisSession.add(pkg)
                    }
                    return sha
                }
            }
        }
        return synchronized(iconLock) { iconShaCache[pkg] }
    }

    private fun writeBytesAtomically(target: File, bytes: ByteArray): Boolean = runCatching {
        val dir = target.parentFile ?: return false
        if (!dir.exists()) dir.mkdirs()
        val tmp = File(dir, "${target.name}.${System.nanoTime()}.tmp")
        tmp.writeBytes(bytes)
        if (!tmp.renameTo(target)) {
            target.writeBytes(bytes)
            tmp.delete()
        }
        true
    }.getOrDefault(false)

    private fun trimIconCacheDir(dir: File?) {
        if (dir == null || !dir.isDirectory) return
        val files = dir.listFiles()?.filter { it.isFile && it.name.endsWith(".png") } ?: return
        if (files.size <= MAX_ICON_CACHE) return
        files.sortedBy { it.lastModified() }
            .take(files.size - MAX_ICON_CACHE)
            .forEach { runCatching { it.delete() } }
    }

    private fun startScreenSharing(resultCode: Int, data: Intent) {
        screenRequestFromId = null
        screenRequestFromName = null
        mirror.clearScreenRequest()
        screenCapture?.stop()
        screenCapture = null

        // CRITICAL Android 14/15 FGS rule: upgrade to connectedDevice|mediaProjection strictly
        // AFTER user MediaProjection consent and BEFORE calling getMediaProjection().
        isScreenSharing = true
        val upgraded = runCatching {
            startForeground(
                NOTIF_ID,
                buildForegroundNotification(),
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE or
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
            )
        }.isSuccess
        if (!upgraded) {
            isScreenSharing = false
            downgradeForegroundType()
            broadcastScreenState()
            return
        }

        val mpm = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as? MediaProjectionManager
        val projection = runCatching { mpm?.getMediaProjection(resultCode, data) }.getOrNull()
        if (projection == null) {
            isScreenSharing = false
            downgradeForegroundType()
            broadcastScreenState()
            return
        }

        val mgr = ScreenCaptureManager(
            context = this,
            projection = projection,
            ioHandler = io,
            onFrame = { seq, w, h, jpeg ->
                engine.broadcastScreenFrame(seq, w, h, "jpeg", jpeg)
            },
            onStopped = {
                main.post { stopScreenSharing(notifyPeers = true) }
            },
        )
        if (!mgr.start()) {
            isScreenSharing = false
            downgradeForegroundType()
            broadcastScreenState()
            return
        }
        screenCapture = mgr
        engine.sendScreenControl(null, "start_offer", mgr.width, mgr.height, ScreenCaptureManager.TARGET_FPS)
        recordActivity("Screen", "Started live screen sharing")
        broadcastScreenState()
    }

    private fun stopScreenSharing(notifyPeers: Boolean) {
        val wasSharing = isScreenSharing || screenCapture != null
        isScreenSharing = false
        val mgr = screenCapture
        screenCapture = null
        mgr?.stop()
        if (wasSharing) {
            if (notifyPeers) {
                engine.sendScreenControl(null, "stop", 0, 0, 0)
            }
            downgradeForegroundType()
            recordActivity("Screen", "Stopped live screen sharing")
        }
        broadcastScreenState()
    }

    private fun downgradeForegroundType() {
        val notif = buildForegroundNotification()
        runCatching {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        }.onFailure {
            updateForegroundText()
        }
    }

    private fun clearScreenViewer() {
        screenViewerGen.incrementAndGet()
        pendingScreenFrame.set(null)
        screenViewingFromId = null
        screenViewingFromName = null
        lastScreenFramePath = null
        lastScreenSeq = 0
        lastScreenWidth = 0
        lastScreenHeight = 0
        io.post {
            runCatching { File(File(cacheDir, "screen"), "screen_latest.img").delete() }
        }
        broadcastScreenState()
    }

    private fun drainPendingScreenFrames() {
        while (true) {
            val gen = screenViewerGen.get()
            val frame = pendingScreenFrame.getAndSet(null) ?: return
            val dir = File(cacheDir, "screen")
            if (!dir.exists()) dir.mkdirs()
            val target = File(dir, "screen_latest.img")
            if (!writeBytesAtomically(target, frame.data)) continue
            val path = target.absolutePath
            val fromName = peerName(frame.fromId)
            main.post {
                if (screenViewerGen.get() != gen) return@post
                screenViewingFromId = frame.fromId
                screenViewingFromName = fromName
                lastScreenFramePath = path
                lastScreenSeq = frame.seq
                lastScreenWidth = frame.width
                lastScreenHeight = frame.height
                runCatching {
                    sendBroadcast(Intent(MeshIpc.BROADCAST_SCREEN_FRAME).apply {
                        setPackage(packageName)
                        putExtra(MeshIpc.EXTRA_DEVICE_ID, frame.fromId)
                        putExtra(MeshIpc.EXTRA_FROM_NAME, fromName)
                        putExtra(MeshIpc.EXTRA_SCREEN_SEQ, frame.seq)
                        putExtra(MeshIpc.EXTRA_SCREEN_WIDTH, frame.width)
                        putExtra(MeshIpc.EXTRA_SCREEN_HEIGHT, frame.height)
                        putExtra(MeshIpc.EXTRA_FILE_PATH, path)
                    })
                }
            }
        }
    }

    private fun reBroadcastLastScreenFrame() {
        val path = lastScreenFramePath ?: return
        val fromId = screenViewingFromId ?: return
        if (!File(path).exists()) return
        sendBroadcast(Intent(MeshIpc.BROADCAST_SCREEN_FRAME).apply {
            setPackage(packageName)
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_FROM_NAME, screenViewingFromName.orEmpty())
            putExtra(MeshIpc.EXTRA_SCREEN_SEQ, lastScreenSeq)
            putExtra(MeshIpc.EXTRA_SCREEN_WIDTH, lastScreenWidth)
            putExtra(MeshIpc.EXTRA_SCREEN_HEIGHT, lastScreenHeight)
            putExtra(MeshIpc.EXTRA_FILE_PATH, path)
        })
    }

    private fun broadcastNotifs() {
        HomeWidgets.requestRefresh(this)
        val snapshot = mirroredNotifs.toList()
        io.post {
            val arr = JSONArray()
            for (n in snapshot) {
                val acts = JSONArray()
                for ((title, isReply) in n.actions) {
                    acts.put(JSONObject().apply {
                        put("t", title.take(64))
                        put("r", isReply)
                    })
                }
                arr.put(JSONObject().apply {
                    put("fromId", n.fromId)
                    put("fromName", n.fromName)
                    put("fromPlatform", n.fromPlatform)
                    put("key", n.key)
                    put("pkg", n.appPackage)
                    put("app", n.appName)
                    put("title", n.title.take(256))
                    put("body", n.body.take(1024))
                    put("timestamp", n.timestampMs)
                    put("otp", n.otp ?: "")
                    put("iconPath", n.iconPath ?: "")
                    put("actions", acts)
                })
            }
            val target = MeshIpc.notifsStateFile(cacheDir)
            if (!writeBytesAtomically(target, arr.toString().toByteArray(Charsets.UTF_8))) return@post
            val path = target.absolutePath
            main.post {
                runCatching {
                    sendBroadcast(Intent(MeshIpc.BROADCAST_NOTIFS_UPDATE).apply {
                        setPackage(packageName)
                        putExtra(MeshIpc.EXTRA_FILE_PATH, path)
                    })
                }
            }
        }
    }

    private fun broadcastScreenState() {
        sendBroadcast(Intent(MeshIpc.BROADCAST_SCREEN_STATE).apply {
            setPackage(packageName)
            putExtra(MeshIpc.EXTRA_SCREEN_SHARING, isScreenSharing)
            putExtra(MeshIpc.EXTRA_SCREEN_VIEWING_ID, screenViewingFromId.orEmpty())
            putExtra(MeshIpc.EXTRA_SCREEN_VIEWING_NAME, screenViewingFromName.orEmpty())
            putExtra(MeshIpc.EXTRA_SCREEN_REQUEST_ID, screenRequestFromId.orEmpty())
            putExtra(MeshIpc.EXTRA_SCREEN_REQUEST_NAME, screenRequestFromName.orEmpty())
        })
    }

    // --- State & non-PII activity log to UI (atomic JSON file, tiny Binder Intent) ------------

    private fun localLabel() = if (isPhone) "This phone" else "This tablet"

    private fun preview(text: String) = text.replace('|', ' ').replace('\n', ' ').take(140)

    private fun recordHistory(item: HistItem) {
        history.removeAll { it.preview == item.preview && it.isImage == item.isImage }
        if (history.size >= HISTORY_AUTO_CLEAR_AT) {
            // Auto-empty after 50 copies (same rule on every platform).
            history.clear()
            io.post { clipboard.clearCachedImages() }
        }
        history.addFirst(item)
        broadcastState()
    }

    private fun recordActivity(category: String, summary: String) {
        activityLog.addFirst(ActivityEntry(System.currentTimeMillis(), category, summary))
        while (activityLog.size > MAX_ACTIVITY_LOG) {
            activityLog.removeLast()
        }
        broadcastState()
    }

    private fun broadcastState() {
        HomeWidgets.requestRefresh(this)
        val localIdSnap = engine.localDeviceId()
        val listenPortSnap = engine.listenPort()
        val prefsSnap = currentPrefs
        val silentSnap = if (prefsSnap.syncClipboard) silent?.status?.label.orEmpty() else "Paused in Settings"
        val ringingSnap = ringingFrom.orEmpty()
        val onlineMap = HashMap(connectedPeers)
        val pairedRaw = engine.pairedPeers()
        val clipsSnap = history.toList()
        val activitySnap = activityLog.toList()
        val transfersSnap = transferHistory.toList()

        io.post {
            val pairedArr = JSONArray()
            val seenIds = HashSet<String>()
            for (p in pairedRaw) {
                seenIds.add(p.deviceId)
                val onlinePeer = onlineMap[p.deviceId]
                pairedArr.put(JSONObject().apply {
                    put("deviceId", p.deviceId)
                    put("name", onlinePeer?.name ?: p.name)
                    put("platform", onlinePeer?.platform ?: p.platform)
                    put("lastAddr", p.lastAddr ?: "")
                    put("online", onlinePeer != null)
                })
            }
            // Include any connected peer even if pairedPeers() snapshot lagged briefly.
            for (p in onlineMap.values) {
                if (seenIds.add(p.deviceId)) {
                    pairedArr.put(JSONObject().apply {
                        put("deviceId", p.deviceId)
                        put("name", p.name)
                        put("platform", p.platform)
                        put("lastAddr", "")
                        put("online", true)
                    })
                }
            }

            val clipsArr = JSONArray()
            for (h in clipsSnap) {
                clipsArr.put(JSONObject().apply {
                    put("isImage", h.isImage)
                    put("origin", h.origin)
                    put("preview", h.preview)
                    put("imagePath", h.imagePath ?: "")
                })
            }

            val activityArr = JSONArray()
            for (a in activitySnap) {
                activityArr.put(JSONObject().apply {
                    put("ts", a.timestampMs)
                    put("category", a.category)
                    put("summary", a.summary)
                })
            }

            val transfersArr = JSONArray()
            for (t in transfersSnap) {
                transfersArr.put(JSONObject().apply {
                    put("key", t.key)
                    put("peerId", t.peerId)
                    put("peerName", t.peerName)
                    put("name", t.name)
                    put("done", t.done)
                    put("total", t.total)
                    put("incoming", t.incoming)
                    put("state", t.state)
                    put("reason", t.reason ?: "")
                    put("ts", t.timestampMs)
                })
            }

            val root = JSONObject().apply {
                put("localId", localIdSnap)
                put("listenPort", listenPortSnap)
                put("pairedCount", pairedArr.length())
                put("connectionsPaused", prefsSnap.connectionsPaused)
                put("silentStatus", silentSnap)
                put("ringingFrom", ringingSnap)
                put("prefs", JSONObject().apply {
                    put("themeMode", prefsSnap.themeMode)
                    put("connectionsPaused", prefsSnap.connectionsPaused)
                    put("mirrorNotifications", prefsSnap.mirrorNotifications)
                    put("syncClipboard", prefsSnap.syncClipboard)
                    put("playRingSound", prefsSnap.playRingSound)
                    put("shareFiles", prefsSnap.shareFiles)
                })
                put("pairedPeers", pairedArr)
                put("clips", clipsArr)
                put("activity", activityArr)
                put("transfers", transfersArr)
            }

            val target = MeshIpc.meshStateFile(cacheDir)
            if (!writeBytesAtomically(target, root.toString().toByteArray(Charsets.UTF_8))) return@post
            val path = target.absolutePath
            val pairedCountSnap = pairedArr.length()

            main.post {
                runCatching {
                    sendBroadcast(Intent(MeshIpc.BROADCAST_STATE).apply {
                        setPackage(packageName)
                        putExtra(MeshIpc.EXTRA_FILE_PATH, path)
                        putExtra(MeshIpc.EXTRA_LOCAL_ID, localIdSnap)
                        putExtra(MeshIpc.EXTRA_LISTEN_PORT, listenPortSnap)
                        putExtra(MeshIpc.EXTRA_PAIRED_COUNT, pairedCountSnap)
                        putExtra(MeshIpc.EXTRA_PAUSED, prefsSnap.connectionsPaused)
                    })
                }
            }
        }
    }

    private fun broadcastHotspotInfo(info: FfiHotspotInfo) {
        hotspotSsid = info.ssid
        hotspotStatusText = "Active"
        HomeWidgets.requestRefresh(this)
        sendBroadcast(Intent(MeshIpc.BROADCAST_HOTSPOT_INFO).apply {
            setPackage(packageName)
            putExtra(MeshIpc.EXTRA_SSID, info.ssid)
            putExtra(MeshIpc.EXTRA_PASSPHRASE, info.passphrase)
            putExtra(MeshIpc.EXTRA_GO_IP, info.goIp)
            putExtra(MeshIpc.EXTRA_LISTEN_PORT, info.port.toInt())
        })
    }

    private fun buildForegroundNotification(): Notification {
        val openPi = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE
        )
        val n = connectedPeers.size
        val title = when {
            isScreenSharing -> "MeshLink · Sharing screen"
            currentPrefs.connectionsPaused -> "MeshLink paused"
            else -> "MeshLink active"
        }
        val text = when {
            isScreenSharing -> "Live screen sharing is active. Tap Stop Sharing to end."
            currentPrefs.connectionsPaused -> "LAN connections are paused. Open MeshLink to resume."
            n == 0 -> "Waiting for paired devices on this Wi-Fi"
            else -> "Connected to $n device${if (n == 1) "" else "s"}: " +
                connectedPeers.values.joinToString { it.name }
        }
        val b = Notification.Builder(this, CHANNEL_ID)
            .setContentTitle(title)
            .setContentText(text)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentIntent(openPi)
            .setOngoing(true)
        if (isScreenSharing) {
            val stopPi = PendingIntent.getService(
                this,
                1,
                Intent(this, MeshService::class.java).apply { action = MeshIpc.ACTION_SCREEN_STOP },
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            b.addAction(
                Notification.Action.Builder(
                    android.graphics.drawable.Icon.createWithResource(
                        this,
                        android.R.drawable.ic_menu_close_clear_cancel,
                    ),
                    "Stop Sharing",
                    stopPi,
                ).build()
            )
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        return b.build()
    }

    private fun updateForegroundText() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        runCatching { nm.notify(NOTIF_ID, buildForegroundNotification()) }
    }

    private fun startForegroundNotification() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "MeshLink Background Service", NotificationManager.IMPORTANCE_LOW)
        )
        val notif = buildForegroundNotification()
        runCatching {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        }.onFailure {
            Log.w(TAG, "connectedDevice FGS start refused; falling back", it)
            runCatching { startForeground(NOTIF_ID, notif) }
        }
    }

    // --- Home-screen widgets (dev.meshlink.widget) ------------------------------------------------

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // Light/dark or text size changed: placed widgets need recolouring / new breakpoints.
        val stamp = widgetStamp(newConfig)
        if (stamp != widgetConfigStamp) {
            widgetConfigStamp = stamp
            HomeWidgets.refreshAll(this, force = true)
        }
    }

    private fun widgetStamp(c: Configuration): String =
        "${c.uiMode and Configuration.UI_MODE_NIGHT_MASK}/${c.fontScale}"

    private fun clipHash(item: HistItem): Int = 31 * item.preview.hashCode() + if (item.isImage) 1 else 0

    /**
     * What the home-screen widgets show, copied on the main thread (where this state lives).
     * Bounded to [MAX_WIDGET_ROWS] per list; the provider never touches service internals.
     */
    internal fun widgetSnapshot(): HomeWidgetData {
        val online = HashMap(connectedPeers)
        val peers = ArrayList<HomePeer>()
        val seen = HashSet<String>()
        for (p in engine.pairedPeers()) {
            seen.add(p.deviceId)
            val live = online[p.deviceId]
            peers.add(
                HomePeer(p.deviceId, live?.name ?: p.name, live?.platform ?: p.platform, live != null, live?.batteryPercent?.toInt()),
            )
        }
        for (live in online.values) {
            if (live.deviceId !in seen) {
                peers.add(HomePeer(live.deviceId, live.name, live.platform, true, live.batteryPercent?.toInt()))
            }
        }
        return HomeWidgetData(
            running = true,
            paused = currentPrefs.connectionsPaused,
            isPhone = isPhone,
            peers = peers,
            clips = history.take(MAX_WIDGET_ROWS).map {
                HomeClip(it.preview.take(200), it.origin, it.isImage, clipHash(it))
            },
            notifs = mirroredNotifs.take(MAX_WIDGET_ROWS).map {
                HomeNotif(it.appName, it.title.take(120), it.body.take(200), it.fromName, it.timestampMs, it.otp)
            },
            calls = cachedCallLog.take(MAX_WIDGET_ROWS).map {
                HomeCall(it.contactName ?: it.number, it.kind, it.whenUnixMs.toLong(), it.durationS.toInt())
            },
            sms = recentSms.toList(),
            transfers = transferHistory.take(MAX_WIDGET_ROWS).map {
                HomeTransfer(it.name, it.peerName, it.done, it.total, it.incoming, it.state, it.timestampMs)
            },
            activity = activityLog.take(MAX_WIDGET_ROWS).map { HomeLog(it.category, it.summary, it.timestampMs) },
            hotspotStatus = hotspotStatusText,
            hotspotSsid = hotspotSsid,
        )
    }

    companion object {
        private const val FS_OFF =
            "File sharing is off on that device. Turn on Share My Files in its File Transfers page."

        private const val TAG = "MeshService"

        /** Long enough for a SIM picker; a real call goes off-hook within a second or two. */
        private const val DIAL_START_TIMEOUT_MS = 30_000L
        private const val CHANNEL_ID = "meshlink_svc"
        private const val NOTIF_ID = 1001
        private const val HISTORY_AUTO_CLEAR_AT = 50
        private const val MAX_HISTORY_TEXT = 64 * 1024
        private const val MAX_MIRRORED_NOTIFS = 40
        private const val MAX_ACTIVITY_LOG = 100
        private const val MAX_TRANSFER_HISTORY = 30
        private const val MAX_WIDGET_SMS = 8
        private const val MAX_WIDGET_SMS_CHARS = 280
        private const val MAX_WIDGET_ROWS = 8
        private const val MAX_ICON_CACHE = 64
        private const val MAX_ICON_BYTES = 32_768
        private const val PHONE_DATA_SEPARATOR = "---MESHLINK_CALLLOG---"
        private const val SELF_WRITE_SUPPRESS_MS = 1500L
        /** Wait before verifying silent capture after the UI hides (lets a consent dialog finish). */
        private const val PROBE_DELAY_MS = 8000L

        /** The live service in this (`:svc`) process, for same-process helpers. */
        @Volatile
        var instance: MeshService? = null
            private set

        fun start(context: Context) {
            val intent = Intent(context, MeshService::class.java).apply {
                action = MeshIpc.ACTION_START
            }
            runCatching { context.startForegroundService(intent) }
        }
    }
}
