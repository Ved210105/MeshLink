package dev.meshlink.telephony

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.telecom.TelecomManager
import dev.meshlink.notif.MeshNotificationListener

/**
 * Answers, declines, places, and controls hands-free audio (speakerphone & microphone mute) for
 * cellular calls on the Phone when commanded locally or from Mac, Windows, or Tablet.
 *
 * When a call is placed or answered remotely (`remoteOrigin = true`) and no external Bluetooth
 * SCO/BLE headset or wired headset is active, MeshLink automatically switches the Phone to
 * Hands-Free Speakerphone so the user can talk immediately without unlocking or holding the phone.
 *
 * Bluetooth intent: a desktop that is about to carry the call over its Bluetooth hands-free link
 * sends `prefer_bluetooth` first. For [PREFER_BT_WINDOW_MS] the phone then does NOT force the
 * speaker (which would race and steal the route from the computer); the desktop sends
 * `speaker_on` itself if its link fails, and the phone falls back to speaker on its own after the
 * window only if no external route ever opened (e.g. the desktop vanished mid-setup).
 */
class CallController(
    private val context: Context,
    private val smsBridge: SmsBridge,
) {
    private val telecom = context.getSystemService(Context.TELECOM_SERVICE) as? TelecomManager
    private val audio = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
    private val main = Handler(Looper.getMainLooper())
    private var weMutedMic = false

    @Volatile private var preferBluetoothUntil = 0L

    private val autoSpeakerChecks = listOf(
        Runnable { applyAutoSpeakerIfNeeded() },
        Runnable { applyAutoSpeakerIfNeeded() },
        Runnable { applyAutoSpeakerIfNeeded() },
    )

    fun handleCommand(
        action: String,
        callerNumber: String?,
        smsText: String?,
        remoteOrigin: Boolean = false,
    ): Boolean {
        return when (action) {
            "answer" -> answerCall(remoteHandsFree = remoteOrigin)
            "hangup" -> {
                cancelPendingAutoSpeaker()
                // A successfully delivered notification intent may still be a stale reject action.
                endCallViaTelecom() ||
                    MeshNotificationListener.instance?.triggerCallNotificationAction(answer = false) == true
            }
            "decline" -> {
                cancelPendingAutoSpeaker()
                declineCall()
            }
            "silence" -> silenceRinger()
            "decline_sms" -> {
                cancelPendingAutoSpeaker()
                val declined = declineCall()
                if (!callerNumber.isNullOrBlank() && !smsText.isNullOrBlank()) {
                    smsBridge.sendSms(callerNumber, smsText, null)
                }
                declined
            }
            "speaker_on" -> {
                cancelPendingAutoSpeaker()
                preferBluetoothUntil = 0L
                val ok = setSpeakerphone(true)
                // A desktop giving up on Bluetooth sends this while its hands-free link is still
                // closing; Telecom then resets the route to the earpiece. Re-assert briefly
                // (never over a headset: the checks skip when an external route is active).
                if (remoteOrigin) enforceSpeakerAfterRouteReset()
                ok
            }
            "speaker_off" -> {
                cancelPendingAutoSpeaker()
                setSpeakerphone(false)
            }
            "mute_on" -> setMicrophoneMute(true)
            "mute_off" -> setMicrophoneMute(false)
            "prefer_bluetooth" -> preferBluetooth()
            "bluetooth_on" -> requestBluetoothOn()
            else -> false
        }
    }

    /** Reset audio state when a call returns to `idle`. */
    fun onCallIdle() {
        cancelPendingAutoSpeaker()
        preferBluetoothUntil = 0L
        if (weMutedMic) {
            weMutedMic = false
            runCatching { audio?.isMicrophoneMute = false }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            runCatching { audio?.clearCommunicationDevice() }
        }
    }

    /**
     * True when call audio is already routed to an external Bluetooth HFP/BLE headset, car kit,
     * computer HFP link, or wired/USB headset (so automatic speakerphone must not steal audio).
     */
    @Suppress("DEPRECATION")
    fun isExternalAudioActive(): Boolean {
        val am = audio ?: return false
        if (am.isWiredHeadsetOn) return true
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // The communication device is authoritative; isBluetoothScoOn lags behind Telecom
            // route changes (it still reads true right after a hands-free device disconnects).
            val commType = runCatching { am.communicationDevice?.type }.getOrNull()
            return commType != null && isExternalDeviceType(commType)
        }
        return am.isBluetoothScoOn
    }

    private fun isExternalDeviceType(type: Int): Boolean {
        if (type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO ||
            type == AudioDeviceInfo.TYPE_WIRED_HEADSET ||
            type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES ||
            type == AudioDeviceInfo.TYPE_USB_HEADSET ||
            type == AudioDeviceInfo.TYPE_USB_DEVICE ||
            type == AudioDeviceInfo.TYPE_HEARING_AID
        ) {
            return true
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            (type == AudioDeviceInfo.TYPE_BLE_HEADSET || type == AudioDeviceInfo.TYPE_BLE_SPEAKER)
        ) {
            return true
        }
        return false
    }

    @Suppress("DEPRECATION")
    fun setSpeakerphone(enabled: Boolean): Boolean {
        val am = audio ?: return false
        return runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                if (enabled) {
                    val speaker = am.availableCommunicationDevices
                        .firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
                    val routed = if (speaker != null) am.setCommunicationDevice(speaker) else false
                    if (!routed) {
                        am.isSpeakerphoneOn = true
                    }
                } else {
                    am.clearCommunicationDevice()
                    val earpiece = am.availableCommunicationDevices
                        .firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE }
                    if (earpiece != null && am.communicationDevice?.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER) {
                        am.setCommunicationDevice(earpiece)
                    }
                    am.isSpeakerphoneOn = false
                }
            } else {
                am.isSpeakerphoneOn = enabled
            }
            true
        }.getOrDefault(false)
    }

    fun setMicrophoneMute(muted: Boolean): Boolean {
        val am = audio ?: return false
        return runCatching {
            am.isMicrophoneMute = muted
            weMutedMic = muted
            true
        }.getOrDefault(false)
    }

    fun bluetoothEnabled(): Boolean = runCatching {
        (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter?.isEnabled == true
    }.getOrDefault(false)

    /** A desktop asked to carry the next/current call over Bluetooth (see class docs). */
    fun isBluetoothPreferred(): Boolean =
        SystemClock.elapsedRealtime() < preferBluetoothUntil && bluetoothEnabled()

    private fun preferBluetooth(): Boolean {
        if (!bluetoothEnabled()) {
            preferBluetoothUntil = 0L
            return false
        }
        preferBluetoothUntil = SystemClock.elapsedRealtime() + PREFER_BT_WINDOW_MS
        cancelPendingAutoSpeaker()
        return true
    }

    /**
     * Apps can't switch Bluetooth on silently on Android 13+, so show the system "turn on
     * Bluetooth" prompt (directly if allowed from the background, and as a tappable alert).
     */
    @SuppressLint("MissingPermission")
    private fun requestBluetoothOn(): Boolean {
        if (bluetoothEnabled()) return true
        val intent = Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runCatching { context.startActivity(intent) }
        return runCatching {
            val nm = context.getSystemService(NotificationManager::class.java) ?: return@runCatching false
            nm.createNotificationChannel(
                NotificationChannel(ALERT_CHANNEL, "Call audio", NotificationManager.IMPORTANCE_HIGH)
            )
            val pi = PendingIntent.getActivity(
                context,
                REQUEST_BT_CODE,
                intent,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            nm.notify(
                REQUEST_BT_NOTIF,
                Notification.Builder(context, ALERT_CHANNEL)
                    .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
                    .setContentTitle("Turn on Bluetooth")
                    .setContentText("Your computer wants to carry call audio over Bluetooth.")
                    .setContentIntent(pi)
                    .setAutoCancel(true)
                    .setTimeoutAfter(60_000L)
                    .build(),
            )
            true
        }.getOrDefault(false)
    }

    private fun scheduleAutoSpeakerphone(initialDelayMs: Long) {
        cancelPendingAutoSpeaker()
        if (isExternalAudioActive()) return
        if (isBluetoothPreferred()) {
            // Give the desktop's hands-free link the whole window; only a safety net after it.
            val left = (preferBluetoothUntil - SystemClock.elapsedRealtime()).coerceAtLeast(0L)
            main.postDelayed(autoSpeakerChecks[0], left + 200L)
            return
        }
        val offsets = longArrayOf(initialDelayMs, initialDelayMs + 450L, initialDelayMs + 1050L)
        autoSpeakerChecks.forEachIndexed { idx, task ->
            main.postDelayed(task, offsets[idx])
        }
    }

    /**
     * Telecom resets the call route (to the earpiece) when a Bluetooth hands-free device leaves,
     * overriding an earlier speaker request. Re-check over the next few seconds; each check yields
     * to a real headset / wired route. Scheduled unconditionally because Telecom's state is still
     * mid-transition when the request arrives.
     */
    private fun enforceSpeakerAfterRouteReset() {
        cancelPendingAutoSpeaker()
        val offsets = longArrayOf(600L, 1500L, 3000L)
        autoSpeakerChecks.forEachIndexed { idx, task -> main.postDelayed(task, offsets[idx]) }
    }

    private fun cancelPendingAutoSpeaker() {
        autoSpeakerChecks.forEach { main.removeCallbacks(it) }
    }

    private fun applyAutoSpeakerIfNeeded() {
        if (isExternalAudioActive()) return
        setSpeakerphone(true)
    }

    @SuppressLint("MissingPermission")
    private fun silenceRinger(): Boolean {
        return runCatching {
            telecom?.silenceRinger()
            telecom != null
        }.getOrDefault(false)
    }

    /** Place an outgoing cellular call to [rawNumber] on the Phone. */
    @SuppressLint("MissingPermission")
    fun placeCall(rawNumber: String, remoteHandsFree: Boolean = false): Boolean {
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)) return false
        val cleaned = rawNumber.filter { it.isDigit() || it in "+*#,-; " }.trim()
        if (cleaned.none { it.isDigit() }) return false
        val uri = Uri.fromParts("tel", cleaned, null)
        val startSpeaker = remoteHandsFree && !isExternalAudioActive() && !isBluetoothPreferred()

        val hasCallPhone = context.checkSelfPermission(Manifest.permission.CALL_PHONE) ==
            PackageManager.PERMISSION_GRANTED
        if (hasCallPhone) {
            val extras = Bundle().apply {
                if (startSpeaker) {
                    putBoolean(TelecomManager.EXTRA_START_CALL_WITH_SPEAKERPHONE, true)
                }
            }
            // TelecomManager.placeCall works reliably from a foreground service on Android 14+.
            val placed = runCatching {
                telecom?.placeCall(uri, extras)
                telecom != null
            }.getOrDefault(false)
            if (placed) {
                if (remoteHandsFree) scheduleAutoSpeakerphone(initialDelayMs = 150L)
                return true
            }
            val started = runCatching {
                context.startActivity(
                    Intent(Intent.ACTION_CALL, uri).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        if (startSpeaker) {
                            putExtra(TelecomManager.EXTRA_START_CALL_WITH_SPEAKERPHONE, true)
                        }
                    }
                )
                true
            }.getOrDefault(false)
            if (started && remoteHandsFree) scheduleAutoSpeakerphone(initialDelayMs = 200L)
            return started
        }
        // Fallback when CALL_PHONE isn't granted yet: open the dialer pre-filled.
        return runCatching {
            context.startActivity(
                Intent(Intent.ACTION_DIAL, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            true
        }.getOrDefault(false)
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun answerCall(remoteHandsFree: Boolean = false): Boolean {
        val answeredViaNotif =
            MeshNotificationListener.instance?.triggerCallNotificationAction(answer = true) == true
        val answered = if (answeredViaNotif) {
            true
        } else if (context.checkSelfPermission(Manifest.permission.ANSWER_PHONE_CALLS) ==
            PackageManager.PERMISSION_GRANTED
        ) {
            runCatching {
                telecom?.acceptRingingCall()
                telecom != null
            }.getOrDefault(false)
        } else {
            false
        }
        if (answered && remoteHandsFree) {
            // Wait 250ms first so any concurrent Bluetooth HFP `ATA` / SCO open from Mac/Windows
            // wins naturally; if no external route opens, switch Phone to Hands-Free Speakerphone.
            scheduleAutoSpeakerphone(initialDelayMs = 250L)
        }
        return answered
    }

    private fun declineCall(): Boolean {
        if (MeshNotificationListener.instance?.triggerCallNotificationAction(answer = false) == true) {
            android.util.Log.i("CallController", "end/decline via call notification action")
            return true
        }
        return endCallViaTelecom()
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun endCallViaTelecom(): Boolean {
        if (context.checkSelfPermission(Manifest.permission.ANSWER_PHONE_CALLS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        val ended = runCatching {
            telecom?.endCall() ?: false
        }.getOrDefault(false)
        android.util.Log.i("CallController", "TelecomManager.endCall accepted=$ended")
        return ended
    }

    companion object {
        /** Covers the desktop's connect timeout plus its voice-link retries. */
        const val PREFER_BT_WINDOW_MS = 15_000L
        private const val ALERT_CHANNEL = "meshlink_call_audio"
        private const val REQUEST_BT_NOTIF = 2101
        private const val REQUEST_BT_CODE = 21
    }
}
