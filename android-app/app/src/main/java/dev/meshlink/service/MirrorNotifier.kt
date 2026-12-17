package dev.meshlink.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import dev.meshlink.core.MeshIpc
import dev.meshlink.notif.OtpExtractor
import dev.meshlink.ui.MainActivity
import java.io.File

/**
 * System notifications for events mirrored from other mesh devices (runs in `:svc`):
 * incoming calls on the phone (Answer / Decline / Answering… / In call), rich mirrored
 * notifications with BOTH real app icons (`setLargeIcon`) AND source device badge
 * (`setSubText("via $fromName")`), Copy OTP, inline Reply, quick actions, and swipe-dismiss sync,
 * plus screen-share consent prompts. Works with the MeshLink UI closed.
 * Never imports Compose or `androidx.lifecycle` (AGENTS.md §4).
 */
class MirrorNotifier(private val context: Context) {
    private val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    init {
        nm.createNotificationChannel(
            NotificationChannel(CH_CALLS, "Calls from your phone", NotificationManager.IMPORTANCE_HIGH)
        )
        nm.createNotificationChannel(
            NotificationChannel(CH_MESSAGES, "Notifications from your phone", NotificationManager.IMPORTANCE_HIGH)
        )
        nm.createNotificationChannel(
            NotificationChannel(CH_SETUP, "Setup reminders", NotificationManager.IMPORTANCE_DEFAULT)
        )
        nm.createNotificationChannel(
            NotificationChannel(CH_RING, "Find My Device alerts", NotificationManager.IMPORTANCE_HIGH)
        )
    }

    fun showRinging(fromName: String) {
        val stop = serviceIntent(REQ_STOP_RING, MeshIpc.ACTION_STOP_RING, mutable = false) {}
        val n = Notification.Builder(context, CH_RING)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle("MeshLink — Find My Device")
            .setContentText("Ringing from $fromName. Tap Stop to silence.")
            .setSubText("via $fromName")
            .setCategory(Notification.CATEGORY_ALARM)
            .setOngoing(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_HOME))
            .addAction(
                Notification.Action.Builder(
                    icon(android.R.drawable.ic_menu_close_clear_cancel),
                    "Stop Ringing",
                    stop
                ).build()
            )
            .build()
        runCatching { nm.notify(ID_RING, n) }
    }

    fun clearRinging() {
        nm.cancel(ID_RING)
    }

    fun showCall(fromId: String, fromName: String, callId: Int, who: String) {
        val answer = serviceIntent(REQ_CALL_ANSWER, MeshIpc.ACTION_MIRROR_CALL, mutable = false) {
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_CALL_ID, callId)
            putExtra(MeshIpc.EXTRA_CALL_ACTION, "answer")
        }
        val decline = serviceIntent(REQ_CALL_DECLINE, MeshIpc.ACTION_MIRROR_CALL, mutable = false) {
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_CALL_ID, callId)
            putExtra(MeshIpc.EXTRA_CALL_ACTION, "decline")
        }
        val n = Notification.Builder(context, CH_CALLS)
            .setSmallIcon(android.R.drawable.sym_call_incoming)
            .setContentTitle("Incoming call")
            .setContentText(who)
            .setSubText("via ${fromName.ifBlank { "Phone" }}")
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_CALLS))
            .addAction(Notification.Action.Builder(icon(android.R.drawable.sym_action_call), "Answer", answer).build())
            .addAction(Notification.Action.Builder(icon(android.R.drawable.ic_menu_close_clear_cancel), "Decline", decline).build())
            .build()
        runCatching { nm.notify(ID_CALL, n) }
    }

    /** Non-optimistic state while waiting for Phone to confirm `OffHook`. */
    fun showAnswering(fromId: String, fromName: String, callId: Int, who: String) {
        val decline = serviceIntent(REQ_CALL_DECLINE, MeshIpc.ACTION_MIRROR_CALL, mutable = false) {
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_CALL_ID, callId)
            putExtra(MeshIpc.EXTRA_CALL_ACTION, "decline")
        }
        val n = Notification.Builder(context, CH_CALLS)
            .setSmallIcon(android.R.drawable.sym_call_outgoing)
            .setContentTitle("Answering…")
            .setContentText(who)
            .setSubText("via ${fromName.ifBlank { "Phone" }}")
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_CALLS))
            .addAction(Notification.Action.Builder(icon(android.R.drawable.ic_menu_close_clear_cancel), "Cancel", decline).build())
            .build()
        runCatching { nm.notify(ID_CALL, n) }
    }

    fun clearCall() {
        nm.cancel(ID_CALL)
    }

    /** This device answered the call and Phone confirmed `OffHook`. */
    fun showInCall(fromId: String, fromName: String, callId: Int) {
        val hangup = serviceIntent(REQ_CALL_DECLINE, MeshIpc.ACTION_MIRROR_CALL, mutable = false) {
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_CALL_ID, callId)
            putExtra(MeshIpc.EXTRA_CALL_ACTION, "hangup")
        }
        val n = Notification.Builder(context, CH_CALLS)
            .setSmallIcon(android.R.drawable.sym_call_outgoing)
            .setContentTitle("Connected call")
            .setContentText("Voice audio plays on your phone or its Bluetooth headset.")
            .setSubText("via ${fromName.ifBlank { "Phone" }}")
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_CALLS))
            .addAction(Notification.Action.Builder(icon(android.R.drawable.ic_menu_close_clear_cancel), "End call", hangup).build())
            .build()
        runCatching { nm.notify(ID_CALL, n) }
    }

    /**
     * Rich mirrored notification ALWAYS including BOTH:
     * - Real app icon (`setLargeIcon`) when cached PNG exists on disk
     * - Source device badge (`setSubText("via $fromName")`)
     * Plus smart Copy OTP (with `EXTRA_IS_SENSITIVE`), inline Reply (`RemoteInput`), quick actions,
     * and `setDeleteIntent` for dismissal sync back to the source device.
     */
    fun showMirroredNotification(
        fromId: String,
        fromName: String,
        key: String,
        appName: String,
        title: String,
        text: String,
        actions: List<Pair<String, Boolean>>,
        otp: String?,
        iconPath: String?,
        onlyAlertOnce: Boolean = false,
    ) {
        val id = notifIdForKey(key)
        val reqBase = (id - ID_MESSAGE_BASE) * 8 + REQ_MIRROR_BASE
        val sourceLabel = fromName.ifBlank { "Paired device" }
        val displayTitle = when {
            title.isNotEmpty() && appName.isNotEmpty() -> "$appName · $title"
            title.isNotEmpty() -> title
            else -> appName.ifEmpty { "Notification ($sourceLabel)" }
        }

        val deletePi = serviceIntent(reqBase + 7, MeshIpc.ACTION_DISMISS_NOTIF, mutable = false) {
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
            putExtra(MeshIpc.EXTRA_INDEX, id)
        }

        val builder = Notification.Builder(context, CH_MESSAGES)
            .setSmallIcon(android.R.drawable.sym_action_chat)
            .setContentTitle(displayTitle)
            .setContentText(text)
            .setSubText("via $sourceLabel")
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .setOnlyAlertOnce(onlyAlertOnce)
            .setContentIntent(openApp(tab = MeshIpc.TAB_ALERTS))
            .setDeleteIntent(deletePi)

        val largeIconBmp: Bitmap? = iconPath?.let { path ->
            val file = File(path)
            if (file.exists()) runCatching { BitmapFactory.decodeFile(path) }.getOrNull() else null
        }
        if (largeIconBmp != null) {
            builder.setLargeIcon(largeIconBmp)
        }

        var addedActions = 0
        if (!otp.isNullOrEmpty()) {
            val copyPi = serviceIntent(reqBase + 1, MeshIpc.ACTION_COPY_OTP, mutable = false) {
                putExtra(MeshIpc.EXTRA_OTP_CODE, otp)
                putExtra(MeshIpc.EXTRA_INDEX, id)
            }
            builder.addAction(
                Notification.Action.Builder(
                    icon(android.R.drawable.ic_menu_edit),
                    "Copy OTP $otp",
                    copyPi,
                ).build()
            )
            addedActions++
        }

        for ((actIndex, pair) in actions.withIndex()) {
            if (addedActions >= MAX_NOTIF_ACTIONS) break
            val (actTitle, isReply) = pair
            val reqCode = reqBase + 2 + addedActions
            if (isReply) {
                val label = actTitle.ifBlank { "Reply" }
                val replyPi = serviceIntent(reqCode, MeshIpc.ACTION_MIRROR_REPLY, mutable = true) {
                    putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
                    putExtra(MeshIpc.EXTRA_MIRROR_KIND, "notif")
                    putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
                    putExtra(MeshIpc.EXTRA_ACTION_INDEX, actIndex)
                    putExtra(MeshIpc.EXTRA_INDEX, id)
                }
                val remoteInput = RemoteInput.Builder(MeshIpc.REMOTE_INPUT_KEY)
                    .setLabel(label)
                    .build()
                builder.addAction(
                    Notification.Action.Builder(
                        icon(android.R.drawable.ic_menu_send),
                        label,
                        replyPi,
                    )
                        .addRemoteInput(remoteInput)
                        .setAllowGeneratedReplies(true)
                        .build()
                )
                addedActions++
            } else if (actTitle.isNotBlank()) {
                val actPi = serviceIntent(reqCode, MeshIpc.ACTION_MIRROR_NOTIF_ACTION, mutable = false) {
                    putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
                    putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
                    putExtra(MeshIpc.EXTRA_ACTION_INDEX, actIndex)
                    putExtra(MeshIpc.EXTRA_INDEX, id)
                }
                builder.addAction(
                    Notification.Action.Builder(
                        icon(android.R.drawable.ic_menu_send),
                        actTitle,
                        actPi,
                    ).build()
                )
                addedActions++
            }
        }

        try {
            runCatching { nm.notify(id, builder.build()) }
        } finally {
            // Recycle after nm.notify() finishes marshaling the notification Parcel.
            largeIconBmp?.recycle()
        }
    }

    /**
     * SMS alert with inline reply, source device badge, and optional Copy OTP action.
     */
    fun showMessage(
        fromId: String,
        fromName: String,
        kind: String,
        key: String,
        actionIndex: Int,
        title: String,
        text: String,
        address: String?,
    ) {
        val id = notifIdForKey(key)
        val reqBase = (id - ID_MESSAGE_BASE) * 8 + REQ_MIRROR_BASE
        val replyPi = serviceIntent(reqBase + 2, MeshIpc.ACTION_MIRROR_REPLY, mutable = true) {
            putExtra(MeshIpc.EXTRA_DEVICE_ID, fromId)
            putExtra(MeshIpc.EXTRA_MIRROR_KIND, kind)
            putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
            putExtra(MeshIpc.EXTRA_ACTION_INDEX, actionIndex)
            putExtra(MeshIpc.EXTRA_PHONE_NUMBER, address)
            putExtra(MeshIpc.EXTRA_INDEX, id)
        }
        val remoteInput = RemoteInput.Builder(MeshIpc.REMOTE_INPUT_KEY).setLabel("Reply").build()
        val reply = Notification.Action.Builder(icon(android.R.drawable.ic_menu_send), "Reply", replyPi)
            .addRemoteInput(remoteInput)
            .setAllowGeneratedReplies(true)
            .build()
        val b = Notification.Builder(context, CH_MESSAGES)
            .setSmallIcon(android.R.drawable.sym_action_chat)
            .setContentTitle(title)
            .setContentText(text)
            .setSubText("via ${fromName.ifBlank { "Phone" }}")
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_CALLS))
        val otp = OtpExtractor.extract(title, text)
        if (!otp.isNullOrEmpty()) {
            val copyPi = serviceIntent(reqBase + 1, MeshIpc.ACTION_COPY_OTP, mutable = false) {
                putExtra(MeshIpc.EXTRA_OTP_CODE, otp)
                putExtra(MeshIpc.EXTRA_INDEX, id)
            }
            b.addAction(
                Notification.Action.Builder(
                    icon(android.R.drawable.ic_menu_edit),
                    "Copy OTP $otp",
                    copyPi,
                ).build()
            )
        }
        b.addAction(reply)
        runCatching { nm.notify(id, b.build()) }
    }

    fun showScreenRequest(fromName: String) {
        val dismissPi = serviceIntent(REQ_SCREEN_DISMISS, MeshIpc.ACTION_SCREEN_DISMISS_REQUEST, mutable = false) {}
        val n = Notification.Builder(context, CH_MESSAGES)
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle("Screen share request")
            .setContentText("$fromName wants to view your screen. Tap to review.")
            .setSubText("via $fromName")
            .setAutoCancel(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_SCREEN))
            .addAction(
                Notification.Action.Builder(
                    icon(android.R.drawable.ic_menu_close_clear_cancel),
                    "Ignore",
                    dismissPi,
                ).build()
            )
            .build()
        runCatching { nm.notify(ID_SCREEN_REQUEST, n) }
    }

    fun clearScreenRequest() {
        nm.cancel(ID_SCREEN_REQUEST)
    }

    fun cancel(id: Int) {
        if (id != 0) nm.cancel(id)
    }

    fun cancelByKey(key: String) {
        nm.cancel(notifIdForKey(key))
    }

    fun showSilentClipboardPrompt() {
        val n = Notification.Builder(context, CH_SETUP)
            .setSmallIcon(android.R.drawable.ic_menu_info_details)
            .setContentTitle("Tap to resume silent clipboard sync")
            .setContentText("Open MeshLink and tap \"Allow\" when Android asks about device logs.")
            .setAutoCancel(true)
            .setContentIntent(openApp(tab = MeshIpc.TAB_SETTINGS))
            .build()
        runCatching { nm.notify(ID_SILENT_PROMPT, n) }
    }

    fun clearSilentClipboardPrompt() {
        nm.cancel(ID_SILENT_PROMPT)
    }

    private fun notifIdForKey(key: String): Int = ID_MESSAGE_BASE + (key.hashCode() and 0x3FFF)

    private fun icon(res: Int) = Icon.createWithResource(context, res)

    private fun openApp(tab: Int = MeshIpc.TAB_ALERTS): PendingIntent = PendingIntent.getActivity(
        context,
        REQ_OPEN + tab,
        Intent(context, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            putExtra(MeshIpc.EXTRA_OPEN_TAB, tab)
        },
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    )

    private fun serviceIntent(
        req: Int,
        action: String,
        mutable: Boolean,
        fill: Intent.() -> Unit,
    ): PendingIntent {
        val intent = Intent(context, MeshService::class.java).apply {
            this.action = action
            fill()
        }
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or
            if (mutable) PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getService(context, req, intent, flags)
    }

    companion object {
        private const val CH_CALLS = "meshlink_calls"
        private const val CH_MESSAGES = "meshlink_messages"
        private const val CH_SETUP = "meshlink_setup"
        private const val CH_RING = "meshlink_ring"
        private const val ID_CALL = 2001
        private const val ID_SILENT_PROMPT = 2002
        private const val ID_RING = 2003
        private const val ID_SCREEN_REQUEST = 2004
        private const val ID_MESSAGE_BASE = 3000
        private const val MAX_NOTIF_ACTIONS = 3
        private const val REQ_OPEN = 10
        private const val REQ_CALL_ANSWER = 11
        private const val REQ_CALL_DECLINE = 12
        private const val REQ_STOP_RING = 13
        private const val REQ_SCREEN_DISMISS = 14
        private const val REQ_MIRROR_BASE = 100
    }
}
