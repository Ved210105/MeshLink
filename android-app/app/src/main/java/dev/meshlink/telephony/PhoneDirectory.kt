package dev.meshlink.telephony

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.provider.CallLog
import android.provider.ContactsContract
import uniffi.meshlink_ffi.FfiCallLogEntry
import uniffi.meshlink_ffi.FfiContact

/**
 * Reads the Phone's contacts (`ContactsContract`) and recent calls (`CallLog.Calls`) on a
 * background thread for syncing to paired Mac, Windows, and Tablet devices.
 * Never logs phone numbers or names (AGENTS.md §4).
 */
class PhoneDirectory(private val context: Context) {

    private fun granted(perm: String) =
        context.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED

    /**
     * Read all deduplicated phone-book entries, then slice `[offset, offset + limit)`.
     * Returns `(entries, hasMore)`.
     */
    fun readContactsPage(offset: Int, limit: Int): Pair<List<FfiContact>, Boolean> {
        if (!granted(Manifest.permission.READ_CONTACTS)) return emptyList<FfiContact>() to false
        val pageLimit = limit.coerceIn(1, 200)
        val start = offset.coerceAtLeast(0)
        val all = ArrayList<FfiContact>()
        val seen = HashSet<String>()

        runCatching {
            val projection = arrayOf(
                ContactsContract.CommonDataKinds.Phone.DISPLAY_NAME_PRIMARY,
                ContactsContract.CommonDataKinds.Phone.NUMBER,
                ContactsContract.CommonDataKinds.Phone.NORMALIZED_NUMBER,
                ContactsContract.CommonDataKinds.Phone.TYPE,
                ContactsContract.CommonDataKinds.Phone.LABEL,
            )
            context.contentResolver.query(
                ContactsContract.CommonDataKinds.Phone.CONTENT_URI,
                projection,
                null,
                null,
                "${ContactsContract.CommonDataKinds.Phone.DISPLAY_NAME_PRIMARY} COLLATE NOCASE ASC"
            )?.use { c ->
                while (c.moveToNext()) {
                    val name = c.getString(0)?.trim().orEmpty()
                    val num = c.getString(1)?.trim().orEmpty()
                    val norm = c.getString(2)?.trim().takeUnless { it.isNullOrEmpty() }
                        ?: num.filter { it.isDigit() || it == '+' }
                    if (num.isEmpty()) continue
                    val dedupKey = "${name.lowercase()}|$norm"
                    if (!seen.add(dedupKey)) continue
                    val type = c.getInt(3)
                    val customLabel = c.getString(4)
                    val label = ContactsContract.CommonDataKinds.Phone
                        .getTypeLabel(context.resources, type, customLabel)
                        ?.toString()
                        ?.takeIf { it.isNotBlank() }
                    all.add(
                        FfiContact(
                            name = name.ifEmpty { num },
                            number = num,
                            label = label,
                        )
                    )
                }
            }
        }

        if (start >= all.size) return emptyList<FfiContact>() to false
        val end = minOf(all.size, start + pageLimit)
        return all.subList(start, end).toList() to (end < all.size)
    }

    /**
     * Read recent calls from `CallLog.Calls` (requires `READ_CALL_LOG`, available in `full` APK).
     * Returns `(entries, hasMore)`.
     */
    fun readCallLog(beforeUnixMs: Long?, limit: Int): Pair<List<FfiCallLogEntry>, Boolean> {
        if (!granted(Manifest.permission.READ_CALL_LOG)) return emptyList<FfiCallLogEntry>() to false
        val pageLimit = limit.coerceIn(1, 50)
        val out = ArrayList<FfiCallLogEntry>()
        var hasMore = false

        runCatching {
            val projection = arrayOf(
                CallLog.Calls.NUMBER,
                CallLog.Calls.CACHED_NAME,
                CallLog.Calls.TYPE,
                CallLog.Calls.DATE,
                CallLog.Calls.DURATION,
            )
            val sel = if (beforeUnixMs != null) "${CallLog.Calls.DATE} < ?" else null
            val selArgs = if (beforeUnixMs != null) arrayOf(beforeUnixMs.toString()) else null
            context.contentResolver.query(
                CallLog.Calls.CONTENT_URI,
                projection,
                sel,
                selArgs,
                "${CallLog.Calls.DATE} DESC"
            )?.use { c ->
                while (c.moveToNext()) {
                    if (out.size >= pageLimit) {
                        hasMore = true
                        break
                    }
                    val number = c.getString(0)?.trim().orEmpty()
                    if (number.isEmpty()) continue
                    val cachedName = c.getString(1)?.trim()?.takeIf { it.isNotEmpty() }
                    val kind = when (c.getInt(2)) {
                        CallLog.Calls.INCOMING_TYPE -> "incoming"
                        CallLog.Calls.OUTGOING_TYPE -> "outgoing"
                        CallLog.Calls.MISSED_TYPE -> "missed"
                        CallLog.Calls.REJECTED_TYPE -> "rejected"
                        CallLog.Calls.BLOCKED_TYPE -> "blocked"
                        else -> "incoming"
                    }
                    val whenMs = c.getLong(3).coerceAtLeast(0L).toULong()
                    val durationS = c.getLong(4).coerceIn(0L, UInt.MAX_VALUE.toLong()).toUInt()
                    out.add(
                        FfiCallLogEntry(
                            number = number,
                            contactName = cachedName,
                            kind = kind,
                            whenUnixMs = whenMs,
                            durationS = durationS,
                        )
                    )
                }
            }
        }
        return out to hasMore
    }
}
