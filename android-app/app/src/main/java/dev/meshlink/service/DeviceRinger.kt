package dev.meshlink.service

import android.content.Context
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Handler
import android.os.Looper

/**
 * Plays a loud alarm-stream ringtone (bypasses silent/vibrate mode) and blinks the rear camera
 * flashlight for Find My Device (`RING` message, ARCHITECTURE_PLAN.md §6). Runs in `:svc` and
 * always auto-stops after [MAX_RING_MS] so a lost command can never drain the battery.
 */
class DeviceRinger(
    private val context: Context,
    private val onStopped: () -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private var player: MediaPlayer? = null
    private var torchCameraId: String? = null
    private var torchOn = false
    private var active = false

    private val autoStop = Runnable { stop() }
    private val blinkTorch = object : Runnable {
        override fun run() {
            if (!active) return
            toggleTorch(!torchOn)
            main.postDelayed(this, TORCH_BLINK_MS)
        }
    }

    val isRinging: Boolean
        get() = active

    fun start(playSound: Boolean = true) {
        stop()
        active = true
        if (playSound) {
            val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
                ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
                ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
            if (uri != null) {
                runCatching {
                    val mp = MediaPlayer().apply {
                        setAudioAttributes(
                            AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_ALARM)
                                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                                .build()
                        )
                        setDataSource(context, uri)
                        isLooping = true
                        prepare()
                        start()
                    }
                    player = mp
                }
            }
        }
        torchCameraId = findRearFlashCamera()
        if (torchCameraId != null) {
            main.post(blinkTorch)
        }
        main.postDelayed(autoStop, MAX_RING_MS)
    }

    fun stop() {
        val wasActive = active
        active = false
        main.removeCallbacks(autoStop)
        main.removeCallbacks(blinkTorch)
        runCatching {
            player?.stop()
            player?.release()
        }
        player = null
        if (torchOn) {
            toggleTorch(false)
        }
        torchCameraId = null
        if (wasActive) {
            onStopped()
        }
    }

    private fun findRearFlashCamera(): String? = runCatching {
        val cm = context.getSystemService(Context.CAMERA_SERVICE) as? CameraManager ?: return null
        cm.cameraIdList.firstOrNull { id ->
            val chars = cm.getCameraCharacteristics(id)
            val hasFlash = chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
            val back = chars.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
            hasFlash && back
        }
    }.getOrNull()

    private fun toggleTorch(on: Boolean) {
        val id = torchCameraId ?: return
        runCatching {
            val cm = context.getSystemService(Context.CAMERA_SERVICE) as? CameraManager ?: return
            cm.setTorchMode(id, on)
            torchOn = on
        }
    }

    companion object {
        private const val MAX_RING_MS = 30_000L
        private const val TORCH_BLINK_MS = 600L
    }
}
