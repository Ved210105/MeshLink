package dev.meshlink.telephony

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony
import dev.meshlink.core.MeshIpc
import dev.meshlink.service.MeshService

/** Forwards incoming SMS on the Phone to `MeshService` for broadcast to Mac, Windows, and Tablet. */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val messages = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
        if (messages.isEmpty()) return

        val address = messages.first().originatingAddress ?: return
        val body = messages.joinToString(separator = "") { it.messageBody.orEmpty() }
        if (body.isEmpty()) return

        context.startService(Intent(context, MeshService::class.java).apply {
            action = MeshIpc.ACTION_SMS_EVENT
            putExtra(MeshIpc.EXTRA_PHONE_NUMBER, address)
            putExtra(MeshIpc.EXTRA_SMS_BODY, body)
        })
    }
}
