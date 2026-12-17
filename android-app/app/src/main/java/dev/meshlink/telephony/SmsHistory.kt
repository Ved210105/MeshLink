package dev.meshlink.telephony

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.ContactsContract
import android.provider.Telephony
import uniffi.meshlink_ffi.FfiSmsMessage
import uniffi.meshlink_ffi.FfiSmsThread

/**
 * Reads the phone's SMS conversations (`Telephony.Sms`) for the desktop Messages view.
 *
 * Requires `READ_SMS`, which only the `full` build declares; without it every call returns an
 * empty page so the desktop can explain what to enable. Runs on the service's IO thread and
 * never logs numbers or message text (AGENTS.md §4). MMS is not included.
 */
class SmsHistory(private val context: Context) {

    private val nameCache = HashMap<String, String?>()

    private fun granted(perm: String) =
        context.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED

    private fun isOutgoing(type: Int) = when (type) {
        Telephony.Sms.MESSAGE_TYPE_SENT,
        Telephony.Sms.MESSAGE_TYPE_OUTBOX,
        Telephony.Sms.MESSAGE_TYPE_FAILED,
        Telephony.Sms.MESSAGE_TYPE_QUEUED -> true
        else -> false
    }

    private class ThreadAcc(
        val threadId: Long,
        val snippet: String,
        val lastMs: Long,
    ) {
        val addresses = LinkedHashSet<String>()
        var unread = 0
    }

    /**
     * Conversations newest first, sliced `[offset, offset + limit)`. Returns `(threads, hasMore)`.
     */
    fun readThreads(offset: Int, limit: Int): Pair<List<FfiSmsThread>, Boolean> {
        if (!granted(Manifest.permission.READ_SMS)) return emptyList<FfiSmsThread>() to false
        val pageLimit = limit.coerceIn(1, 50)
        val want = offset.coerceAtLeast(0) + pageLimit + 1
        val threads = LinkedHashMap<Long, ThreadAcc>()
        runCatching {
            context.contentResolver.query(
                Telephony.Sms.CONTENT_URI,
                arrayOf(
                    Telephony.Sms.THREAD_ID,
                    Telephony.Sms.ADDRESS,
                    Telephony.Sms.BODY,
                    Telephony.Sms.DATE,
                    Telephony.Sms.TYPE,
                    Telephony.Sms.READ,
                ),
                null,
                null,
                "${Telephony.Sms.DATE} DESC",
            )?.use { c ->
                var scanned = 0
                while (c.moveToNext() && scanned < MAX_SCAN_ROWS) {
                    scanned++
                    val tid = c.getLong(0)
                    val addr = c.getString(1)?.trim().orEmpty()
                    var acc = threads[tid]
                    if (acc == null) {
                        // Enough conversations collected: stop opening new ones.
                        if (threads.size >= want) continue
                        acc = ThreadAcc(
                            threadId = tid,
                            snippet = c.getString(2).orEmpty().take(SNIPPET_CHARS),
                            lastMs = c.getLong(3),
                        )
                        threads[tid] = acc
                    }
                    if (addr.isNotEmpty() && acc.addresses.size < 8) acc.addresses.add(addr)
                    val type = c.getInt(4)
                    if (type == Telephony.Sms.MESSAGE_TYPE_INBOX && c.getInt(5) == 0) acc.unread++
                }
            }
        }
        val all = threads.values.toList()
        val start = offset.coerceAtLeast(0)
        if (start >= all.size) return emptyList<FfiSmsThread>() to false
        val end = minOf(all.size, start + pageLimit)
        val page = all.subList(start, end).map { t ->
            val first = t.addresses.firstOrNull().orEmpty()
            FfiSmsThread(
                threadId = t.threadId.toULong(),
                addresses = t.addresses.toList(),
                contactName = if (t.addresses.size == 1) lookupName(first) else null,
                snippet = t.snippet,
                lastUnixMs = t.lastMs.coerceAtLeast(0L).toULong(),
                unread = t.unread.toUInt(),
            )
        }
        return page to (end < all.size)
    }

    /**
     * Messages of one conversation, newest first, strictly older than [beforeUnixMs] when given.
     * Returns `(messages, hasMore)`.
     */
    fun readMessages(threadId: Long, beforeUnixMs: Long?, limit: Int): Pair<List<FfiSmsMessage>, Boolean> {
        if (!granted(Manifest.permission.READ_SMS)) return emptyList<FfiSmsMessage>() to false
        val pageLimit = limit.coerceIn(1, 100)
        val out = ArrayList<FfiSmsMessage>(pageLimit)
        var more = false
        val selection = buildString {
            append("${Telephony.Sms.THREAD_ID} = ?")
            if (beforeUnixMs != null) append(" AND ${Telephony.Sms.DATE} < ?")
        }
        val args = if (beforeUnixMs != null) {
            arrayOf(threadId.toString(), beforeUnixMs.toString())
        } else {
            arrayOf(threadId.toString())
        }
        runCatching {
            context.contentResolver.query(
                Telephony.Sms.CONTENT_URI,
                arrayOf(
                    Telephony.Sms._ID,
                    Telephony.Sms.ADDRESS,
                    Telephony.Sms.BODY,
                    Telephony.Sms.DATE,
                    Telephony.Sms.TYPE,
                    Telephony.Sms.READ,
                ),
                selection,
                args,
                "${Telephony.Sms.DATE} DESC",
            )?.use { c ->
                while (c.moveToNext()) {
                    if (out.size >= pageLimit) {
                        more = true
                        break
                    }
                    out.add(
                        FfiSmsMessage(
                            id = c.getLong(0).toULong(),
                            threadId = threadId.toULong(),
                            address = c.getString(1)?.trim().orEmpty(),
                            body = c.getString(2).orEmpty().take(BODY_CHARS),
                            whenUnixMs = c.getLong(3).coerceAtLeast(0L).toULong(),
                            outgoing = isOutgoing(c.getInt(4)),
                            read = c.getInt(5) != 0,
                        )
                    )
                }
            }
        }
        return out to more
    }

    private fun lookupName(number: String): String? {
        if (number.isEmpty() || !granted(Manifest.permission.READ_CONTACTS)) return null
        return nameCache.getOrPut(number) {
            runCatching {
                val uri = Uri.withAppendedPath(
                    ContactsContract.PhoneLookup.CONTENT_FILTER_URI,
                    Uri.encode(number),
                )
                context.contentResolver.query(
                    uri,
                    arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME),
                    null,
                    null,
                    null,
                )?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
            }.getOrNull()
        }
    }

    private companion object {
        /** Upper bound on rows scanned per conversations page (keeps the query fast). */
        const val MAX_SCAN_ROWS = 20_000
        const val SNIPPET_CHARS = 200
        /** Long messages are cut so one page stays well inside a single transfer. */
        const val BODY_CHARS = 2_000
    }
}
