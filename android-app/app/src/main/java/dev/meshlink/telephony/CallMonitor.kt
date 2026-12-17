package dev.meshlink.telephony

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.ContactsContract
import android.telephony.PhoneStateListener
import android.telephony.TelephonyCallback
import android.telephony.TelephonyManager
import java.util.concurrent.Executors

/**
 * Monitors incoming/active cellular calls on the Phone (no-op on Tablet).
 * Requires `READ_PHONE_STATE`; with `READ_CALL_LOG` (full flavor) the caller number is known,
 * and with `READ_CONTACTS` the contact name is resolved.
 */
class CallMonitor(
    private val context: Context,
    private val onStateChanged: (callId: Int, state: String, number: String?, contactName: String?) -> Unit,
) {
    private val tm = context.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager
    private val executor = Executors.newSingleThreadExecutor()
    private var callback: TelephonyCallback? = null
    private var legacyListener: PhoneStateListener? = null
    private var usingCallLogMode = false
    private val tracker = CallTracker()

    /** Number of the call currently ringing / active (for "decline + SMS"). */
    val currentNumber: String?
        @Synchronized get() = tracker.number

    /** "idle", "ringing" or "offhook". */
    val currentState: String
        @Synchronized get() = tracker.state

    /** Id of the current/last call (increments on each ring or outgoing dial). */
    val callId: Int
        @Synchronized get() = tracker.callId

    /**
     * Pre-seed an outgoing call placed locally or from a paired desktop/tablet so `callId` and
     * `currentNumber` are known before `CALL_STATE_OFFHOOK` arrives.
     */
    @Synchronized
    fun seedOutgoingCall(number: String): Int = tracker.seedOutgoing(number)

    /** End dialed call [id] if it never started; returns false if it did (or is over). */
    @Synchronized
    fun cancelUnstartedCall(id: Int): Boolean {
        val ev = tracker.cancelSeeded(id) ?: return false
        onStateChanged(ev.callId, ev.state, ev.number, null)
        return true
    }

    private fun granted(p: String) =
        context.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    fun start() {
        val manager = tm ?: return
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)) return
        if (!granted(Manifest.permission.READ_PHONE_STATE)) return

        val wantCallLogMode = granted(Manifest.permission.READ_CALL_LOG)
        // Already registered at the best available permission level.
        if ((legacyListener != null || callback != null) && usingCallLogMode == wantCallLogMode) {
            return
        }
        unregisterListeners()
        usingCallLogMode = wantCallLogMode

        if (wantCallLogMode || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            // The legacy listener is the only API that still reports the incoming number
            // (and is required on Android 10–11 where TelephonyCallback does not exist).
            @Suppress("DEPRECATION")
            val l = object : PhoneStateListener(executor) {
                @Deprecated("Deprecated in Java")
                override fun onCallStateChanged(state: Int, phoneNumber: String?) {
                    handle(state, phoneNumber?.takeIf { it.isNotBlank() })
                }
            }
            legacyListener = l
            @Suppress("DEPRECATION")
            runCatching { manager.listen(l, PhoneStateListener.LISTEN_CALL_STATE) }
            return
        }
        val cb = object : TelephonyCallback(), TelephonyCallback.CallStateListener {
            override fun onCallStateChanged(state: Int) {
                handle(state, null)
            }
        }
        callback = cb
        runCatching { manager.registerTelephonyCallback(executor, cb) }
    }

    private fun unregisterListeners() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            callback?.let { cb -> runCatching { tm?.unregisterTelephonyCallback(cb) } }
        }
        @Suppress("DEPRECATION")
        legacyListener?.let { runCatching { tm?.listen(it, PhoneStateListener.LISTEN_NONE) } }
        callback = null
        legacyListener = null
    }

    @Synchronized
    private fun handle(state: Int, number: String?) {
        val label = when (state) {
            TelephonyManager.CALL_STATE_RINGING -> "ringing"
            TelephonyManager.CALL_STATE_OFFHOOK -> "offhook"
            else -> "idle"
        }
        val ev = tracker.update(label, number) ?: return
        onStateChanged(ev.callId, ev.state, ev.number, ev.number?.let { lookupName(it) })
    }

    private fun lookupName(number: String): String? {
        if (!granted(Manifest.permission.READ_CONTACTS)) return null
        return runCatching {
            val uri = Uri.withAppendedPath(
                ContactsContract.PhoneLookup.CONTENT_FILTER_URI,
                Uri.encode(number)
            )
            context.contentResolver.query(
                uri,
                arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME),
                null,
                null,
                null
            )?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        }.getOrNull()
    }

    fun stop() {
        unregisterListeners()
        executor.shutdown()
    }
}
