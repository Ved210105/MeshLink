package dev.meshlink.telephony

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothHeadset
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.telecom.TelecomManager
import android.util.Log
import androidx.core.content.ContextCompat

/**
 * Phone-side source of truth for call audio: Bluetooth adapter power, which hands-free (HFP)
 * devices are connected, which one carries voice (SCO), and where call audio is routed.
 *
 * Every change is reported (debounced) through [onChange], which MeshService forwards to the
 * desktops as `CALL_AUDIO` so they can show the real link state instead of guessing, fail fast
 * when the phone's Bluetooth is off, and know whether voice actually reached them.
 */
class CallAudioMonitor(
    private val context: Context,
    private val onChange: (Snapshot) -> Unit,
) {
    data class Snapshot(
        val bluetoothOn: Boolean,
        val hfpConnected: List<String>,
        val scoDevice: String?,
        val route: String,
        val inCall: Boolean,
    )

    private val main = Handler(Looper.getMainLooper())
    private val audio = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
    private val telecom = context.getSystemService(Context.TELECOM_SERVICE) as? TelecomManager
    private val adapter: BluetoothAdapter? =
        (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter

    @Volatile private var headset: BluetoothHeadset? = null
    private var last: Snapshot? = null
    private var started = false
    private var forceNext = false

    private val emitTask = Runnable { emit() }

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context, intent: Intent) {
            refresh()
        }
    }

    private val profileListener = object : BluetoothProfile.ServiceListener {
        override fun onServiceConnected(profile: Int, proxy: BluetoothProfile) {
            if (profile == BluetoothProfile.HEADSET) {
                headset = proxy as? BluetoothHeadset
                refresh()
            }
        }

        override fun onServiceDisconnected(profile: Int) {
            if (profile == BluetoothProfile.HEADSET) {
                headset = null
                refresh()
            }
        }
    }

    private var commListener: Any? = null

    fun start() {
        if (started) return
        started = true
        val filter = IntentFilter().apply {
            addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
            addAction(BluetoothHeadset.ACTION_CONNECTION_STATE_CHANGED)
            addAction(BluetoothHeadset.ACTION_AUDIO_STATE_CHANGED)
            addAction(AudioManager.ACTION_SCO_AUDIO_STATE_UPDATED)
        }
        runCatching {
            ContextCompat.registerReceiver(context, receiver, filter, ContextCompat.RECEIVER_EXPORTED)
        }.onFailure { Log.w(TAG, "receiver registration failed", it) }
        connectProxy()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val am = audio
            if (am != null) {
                val l = AudioManager.OnCommunicationDeviceChangedListener { refresh() }
                runCatching { am.addOnCommunicationDeviceChangedListener(context.mainExecutor, l) }
                    .onSuccess { commListener = l }
            }
        }
        refresh(force = true)
    }

    fun stop() {
        if (!started) return
        started = false
        main.removeCallbacks(emitTask)
        runCatching { context.unregisterReceiver(receiver) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val l = commListener as? AudioManager.OnCommunicationDeviceChangedListener
            if (l != null) runCatching { audio?.removeOnCommunicationDeviceChangedListener(l) }
        }
        commListener = null
        headset?.let { h -> runCatching { adapter?.closeProfileProxy(BluetoothProfile.HEADSET, h) } }
        headset = null
    }

    /** Re-read state soon; [force] re-sends even if nothing changed (e.g. a peer just connected). */
    fun refresh(force: Boolean = false) {
        if (force) forceNext = true
        main.removeCallbacks(emitTask)
        main.postDelayed(emitTask, DEBOUNCE_MS)
    }

    /** Latest snapshot (read on demand, e.g. to decide whether Bluetooth is worth waiting for). */
    fun current(): Snapshot = read()

    private fun connectProxy() {
        if (headset != null || !hasConnectPermission()) return
        runCatching { adapter?.getProfileProxy(context, profileListener, BluetoothProfile.HEADSET) }
    }

    private fun emit() {
        if (!started) return
        if (headset == null) connectProxy()
        val snap = read()
        if (snap == last && !forceNext) return
        forceNext = false
        last = snap
        Log.i(
            TAG,
            "audio bt=${snap.bluetoothOn} hfp=${snap.hfpConnected.size} " +
                "sco=${snap.scoDevice != null} route=${snap.route} inCall=${snap.inCall}",
        )
        onChange(snap)
    }

    private fun hasConnectPermission(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
            context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) ==
            PackageManager.PERMISSION_GRANTED

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun read(): Snapshot {
        val btOn = runCatching { adapter?.isEnabled == true }.getOrDefault(false)
        val canConnect = hasConnectPermission()
        val hs = headset
        val connected = if (btOn && canConnect && hs != null) {
            runCatching { hs.connectedDevices.orEmpty() }.getOrDefault(emptyList())
        } else {
            emptyList()
        }
        var sco = connected.firstOrNull { d -> runCatching { hs?.isAudioConnected(d) == true }.getOrDefault(false) }
            ?.let { runCatching { it.address }.getOrNull() }
        val am = audio
        val inCall = runCatching {
            if (context.checkSelfPermission(Manifest.permission.READ_PHONE_STATE) ==
                PackageManager.PERMISSION_GRANTED
            ) {
                telecom?.isInCall == true
            } else {
                false
            }
        }.getOrDefault(false) || am?.mode == AudioManager.MODE_IN_CALL
        var route = "idle"
        if (am != null && inCall) {
            route = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val dev = runCatching { am.communicationDevice }.getOrNull()
                if (dev?.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO && sco == null) {
                    sco = dev.address.takeIf { it.isNotBlank() }
                }
                routeOf(dev?.type, am)
            } else {
                when {
                    am.isBluetoothScoOn -> "bluetooth"
                    am.isWiredHeadsetOn -> "wired"
                    am.isSpeakerphoneOn -> "speaker"
                    else -> "earpiece"
                }
            }
        }
        if (sco != null && inCall) route = "bluetooth"
        return Snapshot(
            bluetoothOn = btOn,
            hfpConnected = connected.mapNotNull { runCatching { it.address }.getOrNull() }.take(4),
            scoDevice = sco,
            route = route,
            inCall = inCall,
        )
    }

    @Suppress("DEPRECATION")
    private fun routeOf(type: Int?, am: AudioManager): String = when (type) {
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BLE_HEADSET,
        AudioDeviceInfo.TYPE_BLE_SPEAKER,
        AudioDeviceInfo.TYPE_HEARING_AID -> "bluetooth"
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "speaker"
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "earpiece"
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_USB_DEVICE -> "wired"
        else -> if (am.isSpeakerphoneOn) "speaker" else "earpiece"
    }

    companion object {
        private const val TAG = "CallAudioMonitor"
        private const val DEBOUNCE_MS = 250L
    }
}
