package dev.meshlink.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import dev.meshlink.MeshApp
import dev.meshlink.clip.ClipboardBridge
import dev.meshlink.clip.SendFilesActivity
import dev.meshlink.core.MeshIpc
import dev.meshlink.core.MeshPrefs
import dev.meshlink.screen.ScreenShareActivity
import dev.meshlink.service.MeshService
import dev.meshlink.ui.screens.ActivityScreen
import dev.meshlink.ui.screens.ClipboardScreen
import dev.meshlink.ui.screens.DevicesScreen
import dev.meshlink.ui.screens.DialerScreen
import dev.meshlink.ui.screens.FilesScreen
import dev.meshlink.ui.screens.HomeScreen
import dev.meshlink.ui.screens.HotspotScreen
import dev.meshlink.ui.screens.NotificationsScreen
import dev.meshlink.ui.screens.ScreenSharingScreen
import dev.meshlink.ui.screens.SettingsScreen
import dev.meshlink.ui.board.LocalWidgetBoard
import dev.meshlink.ui.board.WidgetBoardStore
import dev.meshlink.ui.theme.CascadeState
import dev.meshlink.ui.theme.CountBadge
import dev.meshlink.ui.theme.DeviceAvatar
import dev.meshlink.ui.theme.GlassPanel
import dev.meshlink.ui.theme.IconWell
import dev.meshlink.ui.theme.LocalCascade
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.LocalMotionStyle
import dev.meshlink.ui.theme.LocalReducedMotion
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshMotion
import dev.meshlink.ui.theme.MeshPalette
import dev.meshlink.ui.theme.MeshPhysics
import dev.meshlink.ui.theme.MeshTheme
import dev.meshlink.ui.theme.MeshTokens
import dev.meshlink.ui.theme.StatusPill
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference

/**
 * Killable Jetpack Compose UI process (AGENTS.md §1 & §4).
 *
 * Implements the MeshLink Liquid Glass adaptive shell across 3 form factors:
 * - Phone (`< 600dp`): Edge-to-edge canvas + contextual glass header + floating Liquid Glass
 *   bottom pill bar with spring-sliding active indicator.
 * - Tablet Portrait (`600..839dp`): Translucent glass navigation rail + adaptive 2-column layouts.
 * - Tablet Landscape (`>= 840dp`): System Settings–inspired glass sidebar with device identity card,
 *   grouped categories, tinted icon wells, live badges, and multi-pane productivity workspace.
 */
class MainActivity : ComponentActivity() {

    private lateinit var prefs: MeshPrefs
    private lateinit var boardStore: WidgetBoardStore
    private val mainHandler = Handler(Looper.getMainLooper())
    private val ioExec = Executors.newSingleThreadExecutor()
    private val screenDecodeExec = Executors.newSingleThreadExecutor()
    private val pendingDecodePath = AtomicReference<String?>(null)
    private var clearEndedCallRunnable: Runnable? = null

    private var uiState by mutableStateOf(MeshAppState())
    private var destination by mutableStateOf(MeshDestination.HOME)

    private val permLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            MeshService.start(this)
            sendToService(MeshIpc.ACTION_PERMISSIONS_UPDATED)
            uiState = uiState.copy(statusMessage = "Permissions updated")
        }

    private val stateReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                MeshIpc.BROADCAST_STATE -> {
                    val path = intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH)
                        ?: MeshIpc.meshStateFile(cacheDir).absolutePath
                    loadMeshStateFile(path)
                }
                MeshIpc.BROADCAST_FS_LIST -> onSharedListing(intent)
                MeshIpc.BROADCAST_NOTIFS_UPDATE -> {
                    val path = intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH)
                        ?: MeshIpc.notifsStateFile(cacheDir).absolutePath
                    loadNotifsFile(path)
                }
                MeshIpc.BROADCAST_SCREEN_STATE -> {
                    val isSharing = intent.getBooleanExtra(MeshIpc.EXTRA_SCREEN_SHARING, false)
                    val viewId = intent.getStringExtra(MeshIpc.EXTRA_SCREEN_VIEWING_ID).orEmpty()
                    val viewName = intent.getStringExtra(MeshIpc.EXTRA_SCREEN_VIEWING_NAME).orEmpty()
                    val reqId = intent.getStringExtra(MeshIpc.EXTRA_SCREEN_REQUEST_ID).orEmpty()
                    val reqName = intent.getStringExtra(MeshIpc.EXTRA_SCREEN_REQUEST_NAME).orEmpty()
                    val cur = uiState.screen
                    uiState = uiState.copy(
                        screen = cur.copy(
                            isSharing = isSharing,
                            viewingFromId = viewId,
                            viewingFromName = viewName,
                            requestFromId = reqId,
                            requestFromName = reqName,
                            frameBitmap = if (viewId.isEmpty()) null else cur.frameBitmap,
                            frameWidth = if (viewId.isEmpty()) 0 else cur.frameWidth,
                            frameHeight = if (viewId.isEmpty()) 0 else cur.frameHeight,
                        )
                    )
                }
                MeshIpc.BROADCAST_SCREEN_FRAME -> {
                    val fromId = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID).orEmpty()
                    val fromName = intent.getStringExtra(MeshIpc.EXTRA_FROM_NAME).orEmpty()
                    val w = intent.getIntExtra(MeshIpc.EXTRA_SCREEN_WIDTH, 0)
                    val h = intent.getIntExtra(MeshIpc.EXTRA_SCREEN_HEIGHT, 0)
                    val path = intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH)
                    val cur = uiState.screen
                    uiState = uiState.copy(
                        screen = cur.copy(
                            viewingFromId = fromId.ifEmpty { cur.viewingFromId },
                            viewingFromName = fromName.ifEmpty { cur.viewingFromName },
                            frameWidth = if (w > 0) w else cur.frameWidth,
                            frameHeight = if (h > 0) h else cur.frameHeight,
                        )
                    )
                    if (!path.isNullOrEmpty()) {
                        scheduleScreenDecode(path)
                    }
                }
                MeshIpc.BROADCAST_QR_READY -> {
                    uiState = uiState.copy(pairingUri = intent.getStringExtra(MeshIpc.EXTRA_URI))
                }
                MeshIpc.BROADCAST_CALL_ALERT -> handleCallAlert(intent)
                MeshIpc.BROADCAST_SMS_ALERT -> {
                    val item = SmsAlertUi(
                        fromDeviceId = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID).orEmpty(),
                        fromName = intent.getStringExtra(MeshIpc.EXTRA_FROM_NAME).orEmpty(),
                        address = intent.getStringExtra(MeshIpc.EXTRA_PHONE_NUMBER).orEmpty(),
                        body = intent.getStringExtra(MeshIpc.EXTRA_SMS_BODY).orEmpty(),
                        contactName = intent.getStringExtra(MeshIpc.EXTRA_CONTACT_NAME),
                        timestampMs = System.currentTimeMillis(),
                    )
                    uiState = uiState.copy(
                        recentSms = (listOf(item) + uiState.recentSms).take(25)
                    )
                }
                MeshIpc.BROADCAST_HOTSPOT_INFO -> {
                    val progress = intent.getStringExtra(MeshIpc.EXTRA_HOTSPOT_STATUS)
                    val cur = uiState.hotspot
                    uiState = uiState.copy(
                        hotspot = if (progress != null) {
                            if (progress == "Idle") HotspotInfoUi(status = "Idle")
                            else cur.copy(status = progress)
                        } else {
                            val ssid = intent.getStringExtra(MeshIpc.EXTRA_SSID).orEmpty()
                            val pass = intent.getStringExtra(MeshIpc.EXTRA_PASSPHRASE).orEmpty()
                            val ip = intent.getStringExtra(MeshIpc.EXTRA_GO_IP).orEmpty()
                            val port = intent.getIntExtra(MeshIpc.EXTRA_LISTEN_PORT, 0)
                            HotspotInfoUi(
                                status = "Hotspot active ($ssid)",
                                ssid = ssid,
                                passphrase = pass,
                                goIp = ip,
                                port = port,
                            )
                        }
                    )
                }
                MeshIpc.BROADCAST_PHONE_DATA -> {
                    val path = intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH)
                        ?: MeshIpc.phoneDataFile(cacheDir).absolutePath
                    loadPhoneDataFile(path)
                }
            }
        }
    }

    private val actions: MeshUiActions = object : MeshUiActions {
        override fun navigate(dest: MeshDestination) {
            destination = dest
        }

        override fun setPaused(paused: Boolean) {
            val next = uiState.prefs.copy(connectionsPaused = paused)
            prefs.update(next)
            uiState = uiState.copy(prefs = next)
            sendToService(MeshIpc.ACTION_SET_PAUSED) {
                putExtra(MeshIpc.EXTRA_PAUSED, paused)
            }
        }

        override fun updatePrefs(transform: (MeshPrefs.Snapshot) -> MeshPrefs.Snapshot) {
            val next = transform(uiState.prefs)
            prefs.update(next)
            uiState = uiState.copy(prefs = next)
            sendToService(MeshIpc.ACTION_UPDATE_PREFS) {
                putExtra(MeshIpc.EXTRA_PREF_THEME, next.themeMode)
                putExtra(MeshIpc.EXTRA_PAUSED, next.connectionsPaused)
                putExtra(MeshIpc.EXTRA_PREF_MIRROR_NOTIFS, next.mirrorNotifications)
                putExtra(MeshIpc.EXTRA_PREF_SYNC_CLIP, next.syncClipboard)
                putExtra(MeshIpc.EXTRA_PREF_PLAY_RING, next.playRingSound)
                putExtra(MeshIpc.EXTRA_PREF_SHARE_FILES, next.shareFiles)
            }
        }

        override fun scanQrCode() {
            this@MainActivity.scanQrCode()
        }

        override fun requestPairingQr() {
            sendToService(MeshIpc.ACTION_REQUEST_QR)
        }

        override fun dismissPairingQr() {
            uiState = uiState.copy(pairingUri = null)
        }

        override fun sendClipboardNow() {
            val sent = ClipboardBridge(this@MainActivity).captureAndSendPrimaryClip(explicit = true)
            uiState = uiState.copy(
                statusMessage = if (sent) "Clipboard sent to paired devices" else "Clipboard is empty"
            )
        }

        override fun recopyClip(index: Int) {
            sendToService(MeshIpc.ACTION_RECOPY) { putExtra(MeshIpc.EXTRA_INDEX, index) }
            Toast.makeText(this@MainActivity, "Copied & synced", Toast.LENGTH_SHORT).show()
        }

        override fun clearClipHistory() {
            sendToService(MeshIpc.ACTION_CLEAR_HISTORY)
            uiState = uiState.copy(clips = emptyList())
        }

        override fun browse(deviceId: String, stack: List<Pair<String, String>>, append: Boolean) {
            val cur = uiState.browse
            val entries = if (append) cur.entries else emptyList()
            val req = (cur.requestId + 1) and 0x3FFF_FFFF
            uiState = uiState.copy(
                browse = BrowseUi(deviceId, stack, entries, loading = true, requestId = req)
            )
            sendToService(MeshIpc.ACTION_FS_LIST) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, deviceId)
                putExtra(MeshIpc.EXTRA_FS_PATH, stack.lastOrNull()?.first.orEmpty())
                putExtra(MeshIpc.EXTRA_FS_OFFSET, entries.size)
                putExtra(MeshIpc.EXTRA_FS_REQUEST, req)
            }
            mainHandler.postDelayed({
                val b = uiState.browse
                if (b.loading && b.requestId == req) {
                    uiState = uiState.copy(
                        browse = b.copy(
                            loading = false,
                            message = "No answer. That device may need the latest MeshLink.",
                        )
                    )
                }
            }, 8_000L)
        }

        override fun closeBrowse() {
            // Keep counting so a late answer to the closed page is never shown.
            uiState = uiState.copy(browse = BrowseUi(requestId = uiState.browse.requestId + 1))
        }

        override fun downloadShared(path: String) {
            val b = uiState.browse
            sendToService(MeshIpc.ACTION_FS_GET) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, b.deviceId)
                putExtra(MeshIpc.EXTRA_FS_PATH, path)
                putExtra(MeshIpc.EXTRA_FS_REQUEST, FS_GET_REQUEST)
            }
            Toast.makeText(this@MainActivity, "Download requested", Toast.LENGTH_SHORT).show()
        }

        override fun setShareFiles(enabled: Boolean) {
            updatePrefs { it.copy(shareFiles = enabled) }
            if (enabled) requestSharingAccess()
        }

        override fun pickAndSendFiles(targetDeviceId: String?) {
            startActivity(Intent(this@MainActivity, SendFilesActivity::class.java).apply {
                putExtra(SendFilesActivity.EXTRA_PICK, true)
                targetDeviceId?.let { putExtra(SendFilesActivity.EXTRA_TARGET, it) }
            })
        }

        override fun ringPeer(deviceId: String, name: String, start: Boolean) {
            sendToService(MeshIpc.ACTION_SEND_RING) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, deviceId)
                putExtra(MeshIpc.EXTRA_RING_START, start)
            }
            uiState = uiState.copy(
                statusMessage = if (start) "Ringing $name…" else "Stopped ringing $name"
            )
        }

        override fun stopLocalRinging() {
            sendToService(MeshIpc.ACTION_STOP_RING)
        }

        override fun disconnectPeer(deviceId: String) {
            sendToService(MeshIpc.ACTION_DISCONNECT_PEER) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, deviceId)
            }
        }

        override fun removePeer(deviceId: String) {
            sendToService(MeshIpc.ACTION_REMOVE_PEER) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, deviceId)
            }
        }

        override fun startScreenShare() {
            startActivity(Intent(this@MainActivity, ScreenShareActivity::class.java))
        }

        override fun stopScreenShare() {
            sendToService(MeshIpc.ACTION_SCREEN_STOP)
        }

        override fun requestPeerScreen(deviceId: String, name: String) {
            sendToService(MeshIpc.ACTION_SCREEN_REQUEST) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, deviceId)
            }
            uiState = uiState.copy(statusMessage = "Requested $name's screen…")
        }

        override fun stopViewingScreen() {
            sendToService(MeshIpc.ACTION_SCREEN_STOP_VIEWING)
            uiState = uiState.copy(
                screen = uiState.screen.copy(
                    viewingFromId = "",
                    viewingFromName = "",
                    frameBitmap = null,
                    frameWidth = 0,
                    frameHeight = 0,
                )
            )
        }

        override fun dismissScreenRequest() {
            sendToService(MeshIpc.ACTION_SCREEN_DISMISS_REQUEST)
        }

        override fun startHotspot() {
            sendToService(MeshIpc.ACTION_HOTSPOT_TRIGGER)
        }

        override fun stopHotspot() {
            sendToService(MeshIpc.ACTION_HOTSPOT_STOP)
        }

        override fun dialNumber(number: String) {
            val trimmed = number.trim()
            if (trimmed.none { it.isDigit() }) return
            sendToService(MeshIpc.ACTION_DIAL_NUMBER) {
                putExtra(MeshIpc.EXTRA_PHONE_NUMBER, trimmed)
            }
            uiState = uiState.copy(statusMessage = "Dialing…")
        }

        override fun sendCallCommand(call: CallAlertUi, action: String, smsText: String?) {
            sendToService(MeshIpc.ACTION_CALL_CMD) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, call.fromDeviceId)
                putExtra(MeshIpc.EXTRA_CALL_ID, call.callId)
                putExtra(MeshIpc.EXTRA_CALL_ACTION, action)
                if (smsText != null) putExtra(MeshIpc.EXTRA_SMS_BODY, smsText)
            }
            // Non-optimistic UI transition: Answer moves strictly to "answering" ("Answering…")
            // and only transitions to "offhook" ("Connected") when Phone confirms CallEvent::OffHook.
            when (action) {
                "answer" -> {
                    uiState = uiState.copy(
                        activeCall = call.copy(
                            state = "answering",
                            ownedHere = true,
                            speakerOn = !uiState.isPhone,
                            muted = false,
                        )
                    )
                }
                "speaker_on" -> {
                    uiState = uiState.copy(activeCall = call.copy(speakerOn = true))
                }
                "speaker_off" -> {
                    uiState = uiState.copy(activeCall = call.copy(speakerOn = false))
                }
                "mute_on" -> {
                    uiState = uiState.copy(activeCall = call.copy(muted = true))
                }
                "mute_off" -> {
                    uiState = uiState.copy(activeCall = call.copy(muted = false))
                }
            }
        }

        override fun syncPhoneData() {
            sendToService(MeshIpc.ACTION_SYNC_PHONE_DATA)
        }

        override fun sendSms(toDeviceId: String, address: String, body: String) {
            sendToService(MeshIpc.ACTION_SMS_SEND) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, toDeviceId)
                putExtra(MeshIpc.EXTRA_PHONE_NUMBER, address)
                putExtra(MeshIpc.EXTRA_SMS_BODY, body)
            }
            Toast.makeText(this@MainActivity, "SMS queued", Toast.LENGTH_SHORT).show()
        }

        override fun copyOtp(otp: String) {
            sendToService(MeshIpc.ACTION_COPY_OTP) {
                putExtra(MeshIpc.EXTRA_OTP_CODE, otp)
            }
            uiState = uiState.copy(statusMessage = "Code copied securely")
        }

        override fun copyPlainText(label: String, text: String) {
            runCatching {
                val sensitive = label.contains("pass", ignoreCase = true) ||
                    label.contains("otp", ignoreCase = true) ||
                    label.contains("secret", ignoreCase = true) ||
                    label.contains("key", ignoreCase = true)
                ClipboardBridge(this@MainActivity)
                    .writeText(text, sensitive = sensitive)
                Toast.makeText(this@MainActivity, "$label copied", Toast.LENGTH_SHORT).show()
            }
        }

        override fun readClipboardText(): String? {
            return runCatching {
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                val clip = cm.primaryClip ?: return null
                if (clip.itemCount == 0) return null
                clip.getItemAt(0).coerceToText(this@MainActivity)?.toString()
            }.getOrNull()
        }

        override fun sendNotifAction(fromDeviceId: String, key: String, actionIndex: Int, reply: String?) {
            sendToService(MeshIpc.ACTION_NOTIF_ACTION) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, fromDeviceId)
                putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
                putExtra(MeshIpc.EXTRA_ACTION_INDEX, actionIndex)
                if (reply != null) putExtra(MeshIpc.EXTRA_TEXT, reply)
            }
        }

        override fun dismissNotif(fromDeviceId: String, key: String) {
            sendToService(MeshIpc.ACTION_DISMISS_NOTIF) {
                putExtra(MeshIpc.EXTRA_DEVICE_ID, fromDeviceId)
                putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
            }
        }

        override fun clearAllNotifs() {
            sendToService(MeshIpc.ACTION_CLEAR_NOTIFS)
            uiState = uiState.copy(mirroredNotifs = emptyList())
        }

        override fun clearActivity() {
            sendToService(MeshIpc.ACTION_CLEAR_ACTIVITY)
            uiState = uiState.copy(activityLog = emptyList())
        }

        override fun requestCorePermissions() {
            requestCorePermissions(includeTelephony = uiState.isPhone)
        }

        override fun openNotificationListenerSettings() {
            runCatching { startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }
        }

        override fun openOverlaySettings() {
            runCatching {
                startActivity(
                    Intent(
                        Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                        Uri.parse("package:$packageName"),
                    )
                )
            }
        }

        @SuppressLint("BatteryLife")
        override fun openBatteryOptimizationSettings() {
            runCatching {
                startActivity(
                    Intent(
                        Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                        Uri.parse("package:$packageName"),
                    )
                )
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        prefs = MeshPrefs(this)
        boardStore = WidgetBoardStore(this)
        val isPhone = (application as MeshApp).isPhone
        uiState = MeshAppState(
            isPhone = isPhone,
            prefs = prefs.loadSnapshot(),
        )
        MeshService.start(this)
        applyTabExtra(intent)

        if (savedInstanceState == null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestCorePermissions(includeTelephony = isPhone)
        }

        setContent {
            MeshTheme(
                themeMode = uiState.prefs.themeMode,
                motionStyle = boardStore.board.motion,
            ) {
                val pal = LocalMeshPalette.current
                val view = LocalView.current
                if (!view.isInEditMode) {
                    SideEffect {
                        val insetsController = WindowCompat.getInsetsController(window, view)
                        insetsController.isAppearanceLightStatusBars = !pal.isDark
                        insetsController.isAppearanceLightNavigationBars = !pal.isDark
                    }
                }
                CompositionLocalProvider(LocalWidgetBoard provides boardStore) {
                    MeshLinkAdaptiveShell(
                        state = uiState,
                        destination = destination,
                        actions = actions,
                    )
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        applyTabExtra(intent)
    }

    override fun onStart() {
        super.onStart()
        val filter = IntentFilter().apply {
            addAction(MeshIpc.BROADCAST_STATE)
            addAction(MeshIpc.BROADCAST_QR_READY)
            addAction(MeshIpc.BROADCAST_FS_LIST)
            addAction(MeshIpc.BROADCAST_CALL_ALERT)
            addAction(MeshIpc.BROADCAST_SMS_ALERT)
            addAction(MeshIpc.BROADCAST_NOTIF_ALERT)
            addAction(MeshIpc.BROADCAST_NOTIFS_UPDATE)
            addAction(MeshIpc.BROADCAST_HOTSPOT_INFO)
            addAction(MeshIpc.BROADCAST_PHONE_DATA)
            addAction(MeshIpc.BROADCAST_SCREEN_STATE)
            addAction(MeshIpc.BROADCAST_SCREEN_FRAME)
        }
        ContextCompat.registerReceiver(
            this,
            stateReceiver,
            filter,
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        loadMeshStateFile(MeshIpc.meshStateFile(cacheDir).absolutePath)
        loadNotifsFile(MeshIpc.notifsStateFile(cacheDir).absolutePath)
        loadPhoneDataFile(MeshIpc.phoneDataFile(cacheDir).absolutePath)
        sendToService(MeshIpc.ACTION_UI_VISIBLE)
        sendToService(MeshIpc.ACTION_SYNC_PHONE_DATA)
    }

    override fun onStop() {
        runCatching { unregisterReceiver(stateReceiver) }
        sendToService(MeshIpc.ACTION_UI_HIDDEN)
        super.onStop()
    }

    override fun onDestroy() {
        clearEndedCallRunnable?.let { mainHandler.removeCallbacks(it) }
        ioExec.shutdownNow()
        screenDecodeExec.shutdownNow()
        super.onDestroy()
    }

    private fun applyTabExtra(intent: Intent?) {
        val tab = intent?.getIntExtra(MeshIpc.EXTRA_OPEN_TAB, -1) ?: -1
        destination = when (tab) {
            MeshIpc.TAB_HOME -> MeshDestination.HOME
            MeshIpc.TAB_DEVICES -> MeshDestination.DEVICES
            MeshIpc.TAB_CALLS -> MeshDestination.CALLS
            MeshIpc.TAB_ALERTS -> MeshDestination.ALERTS
            MeshIpc.TAB_SCREEN -> MeshDestination.SCREEN
            MeshIpc.TAB_FILES -> MeshDestination.FILES
            MeshIpc.TAB_SETTINGS -> MeshDestination.SETTINGS
            MeshIpc.TAB_CLIPBOARD -> MeshDestination.CLIPBOARD
            MeshIpc.TAB_HOTSPOT -> MeshDestination.HOTSPOT
            MeshIpc.TAB_ACTIVITY -> MeshDestination.ACTIVITY
            else -> destination
        }
    }

    private fun handleCallAlert(intent: Intent) {
        val rawState = intent.getStringExtra(MeshIpc.EXTRA_CALL_STATE).orEmpty()
        val ownedHere = intent.getBooleanExtra(MeshIpc.EXTRA_CALL_OWNED_HERE, false)
        val fromId = intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID).orEmpty()
        val callId = intent.getIntExtra(MeshIpc.EXTRA_CALL_ID, 0)
        val number = intent.getStringExtra(MeshIpc.EXTRA_PHONE_NUMBER)
        val contactName = intent.getStringExtra(MeshIpc.EXTRA_CONTACT_NAME)
        val speakerOn = intent.getBooleanExtra(MeshIpc.EXTRA_CALL_SPEAKER, false)
        val muted = intent.getBooleanExtra(MeshIpc.EXTRA_CALL_MUTED, false)

        clearEndedCallRunnable?.let { mainHandler.removeCallbacks(it) }
        clearEndedCallRunnable = null

        when {
            rawState == "idle" || rawState == "missed" || rawState == "ended" -> {
                val hadCall = uiState.activeCall != null
                if (hadCall) {
                    val prev = uiState.activeCall!!
                    uiState = uiState.copy(
                        activeCall = prev.copy(
                            state = "ended",
                            ownedHere = false,
                            speakerOn = false,
                            muted = false,
                        )
                    )
                    val clearTask = Runnable {
                        if (uiState.activeCall?.state == "ended") {
                            uiState = uiState.copy(activeCall = null)
                        }
                    }
                    clearEndedCallRunnable = clearTask
                    mainHandler.postDelayed(clearTask, 3000L)
                } else {
                    uiState = uiState.copy(activeCall = null)
                }
            }
            rawState == "offhook" && !ownedHere -> {
                uiState = uiState.copy(activeCall = null)
            }
            else -> {
                uiState = uiState.copy(
                    activeCall = CallAlertUi(
                        fromDeviceId = fromId,
                        callId = callId,
                        state = rawState,
                        number = number,
                        contactName = contactName,
                        ownedHere = ownedHere,
                        speakerOn = speakerOn,
                        muted = muted,
                    )
                )
            }
        }
    }

    private fun loadMeshStateFile(path: String) {
        runCatching {
            ioExec.execute {
                val f = File(path)
                if (!f.exists()) return@execute
                val raw = runCatching { f.readText(Charsets.UTF_8) }.getOrNull() ?: return@execute
                val root = runCatching { JSONObject(raw) }.getOrNull() ?: return@execute

                val localId = root.optString("localId")
                val listenPort = root.optInt("listenPort", 47820)
                val silentStatus = root.optString("silentStatus")
                val ringingFrom = root.optString("ringingFrom")

                val prefsObj = root.optJSONObject("prefs")
                val parsedPrefs = if (prefsObj != null) {
                    MeshPrefs.Snapshot(
                        themeMode = MeshPrefs.normalizeTheme(prefsObj.optString("themeMode", prefs.themeMode)),
                        connectionsPaused = prefsObj.optBoolean("connectionsPaused", false),
                        mirrorNotifications = prefsObj.optBoolean("mirrorNotifications", true),
                        syncClipboard = prefsObj.optBoolean("syncClipboard", true),
                        playRingSound = prefsObj.optBoolean("playRingSound", true),
                        shareFiles = prefsObj.optBoolean("shareFiles", false),
                    )
                } else {
                    prefs.loadSnapshot()
                }

                val peersArr = root.optJSONArray("pairedPeers") ?: JSONArray()
                val pairedPeers = ArrayList<PairedPeerUi>(peersArr.length())
                for (i in 0 until peersArr.length()) {
                    val p = peersArr.optJSONObject(i) ?: continue
                    pairedPeers.add(
                        PairedPeerUi(
                            deviceId = p.optString("deviceId"),
                            name = p.optString("name"),
                            platform = p.optString("platform"),
                            lastAddr = p.optString("lastAddr"),
                            online = p.optBoolean("online"),
                        )
                    )
                }

                val clipsArr = root.optJSONArray("clips") ?: JSONArray()
                val clips = ArrayList<ClipRowUi>(clipsArr.length())
                for (i in 0 until clipsArr.length()) {
                    val c = clipsArr.optJSONObject(i) ?: continue
                    clips.add(
                        ClipRowUi(
                            isImage = c.optBoolean("isImage"),
                            originName = c.optString("origin"),
                            preview = c.optString("preview"),
                            imagePath = c.optString("imagePath").ifEmpty { null },
                        )
                    )
                }

                val actArr = root.optJSONArray("activity") ?: JSONArray()
                val activity = ArrayList<ActivityItemUi>(actArr.length())
                for (i in 0 until actArr.length()) {
                    val a = actArr.optJSONObject(i) ?: continue
                    activity.add(
                        ActivityItemUi(
                            timestampMs = a.optLong("ts"),
                            category = a.optString("category"),
                            summary = a.optString("summary"),
                        )
                    )
                }

                val trArr = root.optJSONArray("transfers") ?: JSONArray()
                val transfers = ArrayList<TransferUi>(trArr.length())
                for (i in 0 until trArr.length()) {
                    val t = trArr.optJSONObject(i) ?: continue
                    transfers.add(
                        TransferUi(
                            key = t.optString("key"),
                            peerId = t.optString("peerId"),
                            peerName = t.optString("peerName"),
                            name = t.optString("name"),
                            done = t.optLong("done"),
                            total = t.optLong("total"),
                            incoming = t.optBoolean("incoming"),
                            state = t.optString("state"),
                            reason = t.optString("reason"),
                            timestampMs = t.optLong("ts"),
                        )
                    )
                }

                runOnUiThread {
                    uiState = uiState.copy(
                        localId = localId,
                        listenPort = listenPort,
                        pairedPeers = pairedPeers,
                        clips = clips,
                        activityLog = activity,
                        transfers = transfers,
                        prefs = parsedPrefs,
                        silentStatus = silentStatus,
                        ringingFrom = ringingFrom,
                    )
                }
            }
        }
    }

    private fun loadNotifsFile(path: String) {
        runCatching {
            ioExec.execute {
                val f = File(path)
                if (!f.exists()) return@execute
                val raw = runCatching { f.readText(Charsets.UTF_8) }.getOrNull() ?: return@execute
                val arr = runCatching { JSONArray(raw) }.getOrNull() ?: return@execute
                val out = ArrayList<MirroredNotifUi>(arr.length())
                for (i in 0 until arr.length()) {
                    val obj = arr.optJSONObject(i) ?: continue
                    val actsJson = obj.optJSONArray("actions") ?: JSONArray()
                    val acts = ArrayList<NotifActionUi>(actsJson.length())
                    for (j in 0 until actsJson.length()) {
                        val a = actsJson.optJSONObject(j) ?: continue
                        acts.add(NotifActionUi(a.optString("t"), a.optBoolean("r")))
                    }
                    out.add(
                        MirroredNotifUi(
                            fromDeviceId = obj.optString("fromId"),
                            fromName = obj.optString("fromName").ifEmpty { "Paired device" },
                            fromPlatform = obj.optString("fromPlatform"),
                            key = obj.optString("key"),
                            appPackage = obj.optString("pkg"),
                            appName = obj.optString("app"),
                            title = obj.optString("title"),
                            body = obj.optString("body", obj.optString("text")),
                            timestampMs = obj.optLong("timestamp", 0L),
                            otp = obj.optString("otp").ifEmpty { null },
                            iconPath = obj.optString("iconPath", obj.optString("icon")).ifEmpty { null },
                            actions = acts,
                        )
                    )
                }
                runOnUiThread {
                    uiState = uiState.copy(mirroredNotifs = out)
                }
            }
        }
    }

    private fun loadPhoneDataFile(path: String) {
        runCatching {
            ioExec.execute {
                val f = File(path)
                if (!f.exists()) return@execute
                val lines = runCatching { f.readLines(Charsets.UTF_8) }.getOrNull() ?: return@execute
                val sep = lines.indexOf("---MESHLINK_CALLLOG---")
                val rawContacts = if (sep >= 0) lines.subList(0, sep) else lines
                val rawLog = if (sep >= 0) lines.subList(sep + 1, lines.size) else emptyList()

                val contacts = rawContacts.mapNotNull { line ->
                    if (line.isBlank()) return@mapNotNull null
                    val p = line.split("|")
                    if (p.size < 2) null else ContactUi(p[0], p[1], p.getOrNull(2).orEmpty())
                }
                val callLog = rawLog.mapNotNull { line ->
                    if (line.isBlank()) return@mapNotNull null
                    val p = line.split("|")
                    if (p.size < 4) null
                    else CallLogUi(p[0], p[1], p[2], p[3].toLongOrNull() ?: 0L)
                }
                runOnUiThread {
                    uiState = uiState.copy(contacts = contacts, callLog = callLog)
                }
            }
        }
    }

    private fun scheduleScreenDecode(path: String) {
        val prev = pendingDecodePath.getAndSet(path)
        if (prev != null) return
        runCatching {
            screenDecodeExec.execute {
                while (true) {
                    val p = pendingDecodePath.getAndSet(null) ?: return@execute
                    val bmp = runCatching {
                        val file = File(p)
                        if (file.exists()) BitmapFactory.decodeFile(p) else null
                    }.getOrNull()
                    if (bmp != null) {
                        val img = bmp.asImageBitmap()
                        val w = bmp.width
                        val h = bmp.height
                        runOnUiThread {
                            val cur = uiState.screen
                            if (cur.viewingFromId.isNotEmpty()) {
                                uiState = uiState.copy(
                                    screen = cur.copy(
                                        frameBitmap = img,
                                        frameWidth = if (cur.frameWidth == 0) w else cur.frameWidth,
                                        frameHeight = if (cur.frameHeight == 0) h else cur.frameHeight,
                                    )
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    private fun sendToService(action: String, fill: Intent.() -> Unit = {}) {
        runCatching {
            startService(Intent(this, MeshService::class.java).apply {
                this.action = action
                fill()
            })
        }
    }

    private fun scanQrCode() {
        val scanner = GmsBarcodeScanning.getClient(this)
        scanner.startScan()
            .addOnSuccessListener { barcode ->
                val raw = barcode.rawValue ?: return@addOnSuccessListener
                if (raw.startsWith("meshlink://pair?")) {
                    sendToService(MeshIpc.ACTION_PAIR_URI) {
                        putExtra(MeshIpc.EXTRA_URI, raw)
                    }
                    uiState = uiState.copy(statusMessage = "Pairing initiated…")
                } else {
                    uiState = uiState.copy(statusMessage = "Not a MeshLink pairing QR code")
                }
            }
            .addOnFailureListener { e ->
                uiState = uiState.copy(statusMessage = "QR scan failed: ${e.message}")
            }
    }

    private fun onSharedListing(intent: Intent) {
        val path = intent.getStringExtra(MeshIpc.EXTRA_FILE_PATH) ?: return
        val req = intent.getIntExtra(MeshIpc.EXTRA_FS_REQUEST, -1)
        val error = intent.getStringExtra(MeshIpc.EXTRA_FS_ERROR).orEmpty()
        val b = uiState.browse
        if (intent.getStringExtra(MeshIpc.EXTRA_DEVICE_ID) != b.deviceId) return
        if (req == FS_GET_REQUEST) {
            uiState = uiState.copy(browse = b.copy(message = error))
            return
        }
        if (req != b.requestId) return
        val page = runCatching {
            val arr = JSONArray(java.io.File(path).readText())
            List(arr.length()) { i ->
                val o = arr.getJSONObject(i)
                FsEntryUi(o.getString("path"), o.getString("name"), o.getBoolean("dir"), o.getLong("size"))
            }
        }.getOrDefault(emptyList())
        uiState = uiState.copy(
            browse = b.copy(
                entries = b.entries + page,
                more = intent.getBooleanExtra(MeshIpc.EXTRA_FS_MORE, false),
                loading = false,
                message = error,
            )
        )
    }

    /** Photo/video access, plus "All files access" where the build declares it (full). */
    private fun requestSharingAccess() {
        permLauncher.launch(
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
            } else {
                arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
            }
        )
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        @Suppress("DEPRECATION")
        val declared = runCatching {
            packageManager.getPackageInfo(packageName, PackageManager.GET_PERMISSIONS)
                .requestedPermissions.orEmpty().contains(Manifest.permission.MANAGE_EXTERNAL_STORAGE)
        }.getOrDefault(false)
        if (declared && !android.os.Environment.isExternalStorageManager()) {
            runCatching {
                startActivity(
                    Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:$packageName"),
                    )
                )
            }
        }
    }

    private fun requestCorePermissions(includeTelephony: Boolean) {
        val perms = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            perms += Manifest.permission.POST_NOTIFICATIONS
            perms += Manifest.permission.NEARBY_WIFI_DEVICES
            perms += Manifest.permission.READ_MEDIA_IMAGES
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            perms += Manifest.permission.BLUETOOTH_ADVERTISE
            perms += Manifest.permission.BLUETOOTH_CONNECT
            perms += Manifest.permission.BLUETOOTH_SCAN
        }
        if (includeTelephony) {
            perms += Manifest.permission.READ_PHONE_STATE
            perms += Manifest.permission.ANSWER_PHONE_CALLS
            perms += Manifest.permission.CALL_PHONE
            perms += Manifest.permission.READ_CONTACTS
            val declared = runCatching {
                @Suppress("DEPRECATION")
                packageManager.getPackageInfo(packageName, PackageManager.GET_PERMISSIONS)
                    .requestedPermissions?.toSet().orEmpty()
            }.getOrDefault(emptySet())
            for (extra in listOf(
                Manifest.permission.READ_CALL_LOG,
                Manifest.permission.READ_SMS,
                Manifest.permission.SEND_SMS,
                Manifest.permission.RECEIVE_SMS,
            )) {
                if (extra in declared) perms += extra
            }
        }
        if (perms.isNotEmpty()) {
            permLauncher.launch(perms.toTypedArray())
        }
    }
}

// ================================================================================================
// Adaptive Liquid Glass Shell (Phone · Tablet Portrait · Tablet Landscape)
// ================================================================================================

private const val FS_GET_REQUEST = 0x4000_0000

private data class NavSpec(
    val destination: MeshDestination,
    val label: String,
    val icon: ImageVector,
    val colorSelector: (MeshPalette) -> Color,
    val badgeText: String? = null,
    val badgeEmphasis: Boolean = false,
)

private enum class ShellMode {
    PHONE,
    TABLET_PORTRAIT,
    TABLET_LANDSCAPE,
}

@Composable
private fun MeshLinkAdaptiveShell(
    state: MeshAppState,
    destination: MeshDestination,
    actions: MeshUiActions,
) {
    val config = LocalConfiguration.current
    val widthDp = config.screenWidthDp
    val shellMode = when {
        widthDp >= 840 -> ShellMode.TABLET_LANDSCAPE
        widthDp >= 600 -> ShellMode.TABLET_PORTRAIT
        else -> ShellMode.PHONE
    }
    val isTabletLayout = shellMode != ShellMode.PHONE
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current

    val activeTransferCount = state.transfers.count { it.state == "active" }
    val callBadge = state.activeCall?.takeIf { it.state != "ended" }?.let {
        if (it.state == "ringing") "Ring" else "Live"
    }
    val screenLive = state.screen.isSharing ||
        state.screen.viewingFromId.isNotEmpty() ||
        state.screen.requestFromId.isNotEmpty()
    val hotspotLive = state.hotspot.ssid.isNotEmpty() || state.hotspot.status != "Idle"

    val phoneTabs = remember(state.onlinePeers.size, state.mirroredNotifs.size, callBadge) {
        listOf(
            NavSpec(MeshDestination.HOME, "Home", MeshIcons.Home, { it.accent }),
            NavSpec(
                MeshDestination.DEVICES,
                "Devices",
                MeshIcons.Devices,
                { it.indigo },
                badgeText = state.onlinePeers.size.takeIf { it > 0 }?.toString(),
            ),
            NavSpec(
                MeshDestination.CALLS,
                "Calls",
                MeshIcons.Phone,
                { it.green },
                badgeText = callBadge,
                badgeEmphasis = callBadge != null,
            ),
            NavSpec(
                MeshDestination.ALERTS,
                "Alerts",
                MeshIcons.Bell,
                { it.red },
                badgeText = state.mirroredNotifs.size.takeIf { it > 0 }?.toString(),
                badgeEmphasis = state.mirroredNotifs.isNotEmpty(),
            ),
            NavSpec(MeshDestination.SETTINGS, "Settings", MeshIcons.Settings, { it.gray }),
        )
    }

    val portraitRailTabs = remember(
        state.onlinePeers.size,
        state.mirroredNotifs.size,
        callBadge,
        screenLive,
        activeTransferCount,
    ) {
        listOf(
            NavSpec(MeshDestination.HOME, "Home", MeshIcons.Home, { it.accent }),
            NavSpec(
                MeshDestination.DEVICES,
                "Devices",
                MeshIcons.Devices,
                { it.indigo },
                badgeText = state.onlinePeers.size.takeIf { it > 0 }?.toString(),
            ),
            NavSpec(
                MeshDestination.CALLS,
                "Calls",
                MeshIcons.Phone,
                { it.green },
                badgeText = callBadge,
                badgeEmphasis = callBadge != null,
            ),
            NavSpec(
                MeshDestination.ALERTS,
                "Alerts",
                MeshIcons.Bell,
                { it.red },
                badgeText = state.mirroredNotifs.size.takeIf { it > 0 }?.toString(),
                badgeEmphasis = state.mirroredNotifs.isNotEmpty(),
            ),
            NavSpec(
                MeshDestination.SCREEN,
                "Screen",
                MeshIcons.ScreenShare,
                { it.teal },
                badgeText = if (screenLive) "Live" else null,
                badgeEmphasis = screenLive,
            ),
            NavSpec(
                MeshDestination.FILES,
                "Files",
                MeshIcons.Folder,
                { it.accent },
                badgeText = activeTransferCount.takeIf { it > 0 }?.toString(),
                badgeEmphasis = activeTransferCount > 0,
            ),
            NavSpec(MeshDestination.CLIPBOARD, "Clips", MeshIcons.Clipboard, { it.orange }),
            NavSpec(MeshDestination.SETTINGS, "Settings", MeshIcons.Settings, { it.gray }),
        )
    }

    val topLevelSet = when (shellMode) {
        ShellMode.PHONE -> phoneTabs.map { it.destination }.toSet()
        ShellMode.TABLET_PORTRAIT -> portraitRailTabs.map { it.destination }.toSet()
        ShellMode.TABLET_LANDSCAPE -> MeshDestination.entries.toSet()
    }
    val isSubScreen = destination !in topLevelSet

    BackHandler(enabled = destination != MeshDestination.HOME) {
        actions.navigate(MeshDestination.HOME)
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(pal.canvas),
    ) {
        when (shellMode) {
            ShellMode.PHONE -> {
                val navBottomInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                val bottomReserved = 76.dp + navBottomInset

                Column(modifier = Modifier.fillMaxSize()) {
                    TopGlassToolbar(
                        state = state,
                        destination = destination,
                        showBack = isSubScreen,
                        compactTitle = !isSubScreen && destination == MeshDestination.HOME,
                        actions = actions,
                    )
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .padding(horizontal = MeshTokens.Space.phoneGutter),
                    ) {
                        AnimatedDestinationContent(
                            destination = destination,
                            reduced = reduced,
                        ) { dest ->
                            RenderDestination(
                                dest = dest,
                                state = state,
                                actions = actions,
                                isTabletLayout = false,
                                isTabletLandscape = false,
                                bottomContentPadding = bottomReserved,
                            )
                        }
                    }
                }

                PhoneFloatingGlassBar(
                    items = phoneTabs,
                    selected = destination,
                    onSelect = { actions.navigate(it) },
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .navigationBarsPadding()
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }

            ShellMode.TABLET_PORTRAIT -> {
                Row(modifier = Modifier.fillMaxSize()) {
                    TabletGlassRail(
                        items = portraitRailTabs,
                        selected = destination,
                        onSelect = { actions.navigate(it) },
                    )
                    Box(
                        modifier = Modifier
                            .width(0.8.dp)
                            .fillMaxHeight()
                            .background(pal.separator),
                    )
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight(),
                    ) {
                        TopGlassToolbar(
                            state = state,
                            destination = destination,
                            showBack = isSubScreen,
                            compactTitle = false,
                            actions = actions,
                        )
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxWidth()
                                .navigationBarsPadding()
                                .padding(horizontal = 20.dp),
                        ) {
                            AnimatedDestinationContent(
                                destination = destination,
                                reduced = reduced,
                            ) { dest ->
                                RenderDestination(
                                    dest = dest,
                                    state = state,
                                    actions = actions,
                                    isTabletLayout = true,
                                    isTabletLandscape = false,
                                    bottomContentPadding = 16.dp,
                                )
                            }
                        }
                    }
                }
            }

            ShellMode.TABLET_LANDSCAPE -> {
                Row(modifier = Modifier.fillMaxSize()) {
                    TabletLandscapeSidebar(
                        state = state,
                        selected = destination,
                        callBadge = callBadge,
                        screenLive = screenLive,
                        activeTransferCount = activeTransferCount,
                        hotspotLive = hotspotLive,
                        onSelect = { actions.navigate(it) },
                    )
                    Box(
                        modifier = Modifier
                            .width(0.8.dp)
                            .fillMaxHeight()
                            .background(pal.separator),
                    )
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight(),
                    ) {
                        TopGlassToolbar(
                            state = state,
                            destination = destination,
                            showBack = false,
                            compactTitle = false,
                            actions = actions,
                        )
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxWidth()
                                .navigationBarsPadding()
                                .padding(horizontal = MeshTokens.Space.tabletGutter),
                            contentAlignment = Alignment.TopCenter,
                        ) {
                            Box(
                                modifier = Modifier
                                    .widthIn(max = if (destination == MeshDestination.SCREEN) 1600.dp else 1120.dp)
                                    .fillMaxSize(),
                            ) {
                                AnimatedDestinationContent(
                                    destination = destination,
                                    reduced = reduced,
                                ) { dest ->
                                    RenderDestination(
                                        dest = dest,
                                        state = state,
                                        actions = actions,
                                        isTabletLayout = true,
                                        isTabletLandscape = true,
                                        bottomContentPadding = 20.dp,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * Direction-aware page transition: going deeper (later destination) zooms forward — the new page
 * grows in from 94 % and slides from the trailing side while the old page swells and fades;
 * going back plays the mirror image. Each page gets its own [CascadeState] so its cards pop in
 * one after another (`docs/design-system.md` §5).
 */
@Composable
private fun AnimatedDestinationContent(
    destination: MeshDestination,
    reduced: Boolean,
    content: @Composable (MeshDestination) -> Unit,
) {
    val style = LocalMotionStyle.current
    val scaleSpec = MeshPhysics.styled<Float>(0.78f, 420f, style, reduced)
    val slideSpec = MeshPhysics.styled(0.86f, 420f, style, reduced, IntOffset.VisibilityThreshold)
    AnimatedContent(
        targetState = destination,
        transitionSpec = {
            if (reduced) {
                fadeIn(tween(80)) togetherWith fadeOut(tween(80))
            } else {
                val dir = if (targetState.ordinal >= initialState.ordinal) 1 else -1
                val enter = fadeIn(tween(durationMillis = 210, delayMillis = 30)) +
                    scaleIn(scaleSpec, initialScale = if (dir > 0) 0.94f else 1.04f) +
                    slideInHorizontally(slideSpec) { w -> dir * w / 12 }
                val exit = fadeOut(tween(durationMillis = 130)) +
                    scaleOut(tween(durationMillis = 160), targetScale = if (dir > 0) 1.03f else 0.96f) +
                    slideOutHorizontally(tween(durationMillis = 160)) { w -> -dir * w / 20 }
                (enter togetherWith exit).using(SizeTransform(clip = false))
            }
        },
        label = "pageTransition",
    ) { dest ->
        val cascade = remember { CascadeState() }
        CompositionLocalProvider(LocalCascade provides cascade) {
            content(dest)
        }
    }
}

@Composable
private fun RenderDestination(
    dest: MeshDestination,
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
    isTabletLandscape: Boolean,
    bottomContentPadding: androidx.compose.ui.unit.Dp,
) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .padding(bottom = bottomContentPadding),
    ) {
        when (dest) {
            MeshDestination.HOME -> HomeScreen(state, actions, isTabletLayout)
            MeshDestination.DEVICES -> DevicesScreen(state, actions, isTabletLayout)
            MeshDestination.CALLS -> DialerScreen(state, actions, isTabletLayout)
            MeshDestination.ALERTS -> NotificationsScreen(state, actions, isTabletLayout)
            MeshDestination.SCREEN -> ScreenSharingScreen(state, actions, isTabletLayout)
            MeshDestination.FILES -> FilesScreen(state, actions, isTabletLayout)
            MeshDestination.CLIPBOARD -> ClipboardScreen(state, actions, isTabletLayout)
            MeshDestination.HOTSPOT -> HotspotScreen(state, actions, isTabletLayout)
            MeshDestination.ACTIVITY -> ActivityScreen(state, actions)
            MeshDestination.SETTINGS -> SettingsScreen(state, actions, isTabletLandscape)
        }
    }
}

@Composable
private fun TopGlassToolbar(
    state: MeshAppState,
    destination: MeshDestination,
    showBack: Boolean,
    compactTitle: Boolean,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val paused = state.prefs.connectionsPaused
    val onlineCount = state.onlinePeers.size

    val (pillText, pillColor, pulsing) = when {
        paused -> Triple("Paused", pal.orange, false)
        onlineCount > 0 -> Triple("$onlineCount connected", pal.green, false)
        else -> Triple("Listening", pal.accent, true)
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(pal.canvas)
            .statusBarsPadding(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(54.dp)
                .padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier.weight(1f),
            ) {
                if (showBack) {
                    MeshIconButton(
                        icon = MeshIcons.ArrowBack,
                        contentDescription = "Back to Home",
                        onClick = { actions.navigate(MeshDestination.HOME) },
                        size = 36.dp,
                    )
                } else if (compactTitle) {
                    IconWell(
                        icon = MeshIcons.Network,
                        color = pal.accent,
                        size = 28.dp,
                    )
                }
                Text(
                    text = if (compactTitle) "MeshLink" else destination.title,
                    style = MaterialTheme.typography.titleLarge,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                StatusPill(
                    text = pillText,
                    dotColor = pillColor,
                    pulsing = pulsing,
                )
                MeshIconButton(
                    icon = if (paused) MeshIcons.Play else MeshIcons.Pause,
                    contentDescription = if (paused) "Resume mesh connections" else "Pause mesh connections",
                    onClick = { actions.setPaused(!paused) },
                    size = 36.dp,
                )
            }
        }
    }
}

@Composable
private fun PhoneFloatingGlassBar(
    items: List<NavSpec>,
    selected: MeshDestination,
    onSelect: (MeshDestination) -> Unit,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current
    val selectedIdx = items.indexOfFirst { it.destination == selected }

    GlassPanel(
        modifier = modifier
            .fillMaxWidth()
            .height(64.dp),
        shape = RoundedCornerShape(28.dp),
        containerColor = pal.glassFloating,
        elevation = 14.dp,
        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 6.dp),
    ) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
            val tabWidth = maxWidth / items.size
            if (selectedIdx >= 0) {
                val indicatorX by animateDpAsState(
                    targetValue = tabWidth * selectedIdx,
                    animationSpec = MeshMotion.smooth(reduced),
                    label = "phoneNavThumb",
                )
                Box(
                    modifier = Modifier
                        .offset(x = indicatorX)
                        .width(tabWidth)
                        .fillMaxHeight()
                        .padding(horizontal = 2.dp)
                        .clip(RoundedCornerShape(22.dp))
                        .background(pal.accentSoft),
                )
            }

            Row(modifier = Modifier.fillMaxSize()) {
                items.forEach { item ->
                    val isSelected = item.destination == selected
                    val fg by animateColorAsState(
                        targetValue = if (isSelected) pal.accent else pal.textSecondary,
                        animationSpec = MeshMotion.colorSpec(reduced),
                        label = "navItemFg",
                    )
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                            ) {
                                if (!isSelected) {
                                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                    onSelect(item.destination)
                                }
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Box {
                                Icon(
                                    imageVector = item.icon,
                                    contentDescription = item.label,
                                    tint = fg,
                                    modifier = Modifier.size(21.dp),
                                )
                                if (item.badgeText != null) {
                                    Box(
                                        modifier = Modifier
                                            .align(Alignment.TopEnd)
                                            .offset(x = 8.dp, y = (-3).dp)
                                            .clip(CircleShape)
                                            .background(if (item.badgeEmphasis) pal.red else pal.accent)
                                            .padding(horizontal = 4.dp, vertical = 0.5.dp),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Text(
                                            text = item.badgeText,
                                            fontSize = 9.sp,
                                            fontWeight = FontWeight.Bold,
                                            color = Color.White,
                                        )
                                    }
                                }
                            }
                            Text(
                                text = item.label,
                                fontSize = 11.sp,
                                fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                                color = fg,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TabletGlassRail(
    items: List<NavSpec>,
    selected: MeshDestination,
    onSelect: (MeshDestination) -> Unit,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current

    Column(
        modifier = Modifier
            .width(86.dp)
            .fillMaxHeight()
            .background(pal.glassSidebar)
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(vertical = 12.dp, horizontal = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        IconWell(
            icon = MeshIcons.Network,
            color = pal.accent,
            size = 34.dp,
        )
        Spacer(Modifier.height(6.dp))

        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState()),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items.forEach { item ->
                val isSelected = item.destination == selected
                val bg by animateColorAsState(
                    targetValue = if (isSelected) pal.accentSoft else Color.Transparent,
                    animationSpec = MeshMotion.colorSpec(reduced),
                    label = "railBg",
                )
                val fg by animateColorAsState(
                    targetValue = if (isSelected) pal.accent else pal.textSecondary,
                    animationSpec = MeshMotion.colorSpec(reduced),
                    label = "railFg",
                )
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(14.dp))
                        .background(bg)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                        ) {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onSelect(item.destination)
                        }
                        .padding(vertical = 8.dp, horizontal = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Box {
                        Icon(
                            imageVector = item.icon,
                            contentDescription = item.label,
                            tint = fg,
                            modifier = Modifier.size(22.dp),
                        )
                        if (item.badgeText != null) {
                            Box(
                                modifier = Modifier
                                    .align(Alignment.TopEnd)
                                    .offset(x = 9.dp, y = (-3).dp)
                                    .clip(CircleShape)
                                    .background(if (item.badgeEmphasis) pal.red else pal.accent)
                                    .padding(horizontal = 4.dp),
                            ) {
                                Text(
                                    text = item.badgeText,
                                    fontSize = 9.sp,
                                    fontWeight = FontWeight.Bold,
                                    color = Color.White,
                                )
                            }
                        }
                    }
                    Text(
                        text = item.label,
                        fontSize = 11.sp,
                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                        color = fg,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

@Composable
private fun TabletLandscapeSidebar(
    state: MeshAppState,
    selected: MeshDestination,
    callBadge: String?,
    screenLive: Boolean,
    activeTransferCount: Int,
    hotspotLive: Boolean,
    onSelect: (MeshDestination) -> Unit,
) {
    val pal = LocalMeshPalette.current
    val onlineCount = state.onlinePeers.size
    val pairedCount = state.pairedPeers.size

    val groups: List<Pair<String, List<NavSpec>>> = listOf(
        "" to listOf(
            NavSpec(MeshDestination.HOME, "Home", MeshIcons.Home, { it.accent }),
        ),
        "Connectivity" to listOf(
            NavSpec(
                MeshDestination.DEVICES,
                "Devices",
                MeshIcons.Devices,
                { it.indigo },
                badgeText = if (pairedCount > 0) "$onlineCount/$pairedCount" else null,
            ),
            NavSpec(MeshDestination.ACTIVITY, "Activity", MeshIcons.Activity, { it.purple }),
        ),
        "Communication" to listOf(
            NavSpec(
                MeshDestination.ALERTS,
                "Notifications",
                MeshIcons.Bell,
                { it.red },
                badgeText = state.mirroredNotifs.size.takeIf { it > 0 }?.toString(),
                badgeEmphasis = state.mirroredNotifs.isNotEmpty(),
            ),
            NavSpec(
                MeshDestination.CALLS,
                "Calls & Messages",
                MeshIcons.Phone,
                { it.green },
                badgeText = callBadge,
                badgeEmphasis = callBadge != null,
            ),
        ),
        "Tools" to listOf(
            NavSpec(
                MeshDestination.SCREEN,
                "Screen Sharing",
                MeshIcons.ScreenShare,
                { it.teal },
                badgeText = if (screenLive) "Live" else null,
                badgeEmphasis = screenLive,
            ),
            NavSpec(
                MeshDestination.FILES,
                "File Transfers",
                MeshIcons.Folder,
                { it.accent },
                badgeText = activeTransferCount.takeIf { it > 0 }?.toString(),
                badgeEmphasis = activeTransferCount > 0,
            ),
            NavSpec(
                MeshDestination.CLIPBOARD,
                "Clipboard",
                MeshIcons.Clipboard,
                { it.orange },
                badgeText = state.clips.size.takeIf { it > 0 }?.toString(),
            ),
            NavSpec(
                MeshDestination.HOTSPOT,
                "Hotspot",
                MeshIcons.Hotspot,
                { it.green },
                badgeText = if (hotspotLive) "On" else null,
                badgeEmphasis = hotspotLive,
            ),
        ),
    )

    Column(
        modifier = Modifier
            .width(238.dp)
            .fillMaxHeight()
            .background(pal.glassSidebar)
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(horizontal = 12.dp, vertical = 12.dp),
    ) {
        // Identity card at top of sidebar (like macOS / iPadOS System Settings)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .clickable { onSelect(MeshDestination.DEVICES) }
                .padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            DeviceAvatar(
                platform = if (state.isPhone) "android_phone" else "android_tablet",
                online = !state.prefs.connectionsPaused,
                size = 38.dp,
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = if (state.isPhone) "Android Phone" else "Android Tablet",
                    style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val sub = when {
                    state.prefs.connectionsPaused -> "Mesh paused"
                    onlineCount == 0 -> "Listening on LAN"
                    onlineCount == 1 -> "1 device connected"
                    else -> "$onlineCount devices connected"
                }
                Text(
                    text = sub,
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Spacer(Modifier.height(8.dp))

        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            groups.forEach { (header, specs) ->
                if (header.isNotEmpty()) {
                    Spacer(Modifier.height(10.dp))
                    Text(
                        text = header,
                        style = MaterialTheme.typography.labelSmall,
                        color = pal.textTertiary,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 2.dp),
                    )
                }
                specs.forEach { item ->
                    SidebarNavRow(
                        item = item,
                        selected = selected == item.destination,
                        onClick = { onSelect(item.destination) },
                    )
                }
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 6.dp)
                .height(0.8.dp)
                .background(pal.separator),
        )

        SidebarNavRow(
            item = NavSpec(MeshDestination.SETTINGS, "Settings", MeshIcons.Settings, { it.gray }),
            selected = selected == MeshDestination.SETTINGS,
            onClick = { onSelect(MeshDestination.SETTINGS) },
        )
    }
}

@Composable
private fun SidebarNavRow(
    item: NavSpec,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current
    val bg by animateColorAsState(
        targetValue = if (selected) {
            if (pal.isDark) Color.White.copy(alpha = 0.11f) else Color.Black.copy(alpha = 0.07f)
        } else {
            Color.Transparent
        },
        animationSpec = MeshMotion.colorSpec(reduced),
        label = "sidebarRowBg",
    )

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(38.dp)
            .clip(RoundedCornerShape(MeshTokens.Radius.sm))
            .background(bg)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
            ) {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick()
            }
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        IconWell(
            icon = item.icon,
            color = item.colorSelector(pal),
            size = 24.dp,
        )
        Text(
            text = item.label,
            style = MaterialTheme.typography.bodyMedium.copy(
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            ),
            color = if (selected) pal.text else pal.text.copy(alpha = 0.88f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (item.badgeText != null) {
            CountBadge(
                text = item.badgeText,
                emphasized = item.badgeEmphasis,
            )
        }
    }
}
