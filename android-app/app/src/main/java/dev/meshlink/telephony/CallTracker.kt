package dev.meshlink.telephony

/** Pure call state machine behind [CallMonitor]. Not thread-safe: the caller synchronizes. */
internal class CallTracker {
    data class Event(val callId: Int, val state: String, val number: String?)

    var callId = 1
        private set
    var number: String? = null
        private set

    /** "idle", "ringing" or "offhook". */
    var state = "idle"
        private set
    private var seeded = false

    /** An outgoing call was requested: fix its id and number before the system reports it. */
    fun seedOutgoing(rawNumber: String): Int {
        if (state == "idle" && !seeded) {
            callId++
            seeded = true
        }
        rawNumber.trim().takeIf { it.isNotEmpty() }?.let { number = it }
        return callId
    }

    /**
     * The requested call [id] never started (no service, rejected number, cancelled): the system
     * reports no state change for it, so end it here. Returns null if it did start.
     */
    fun cancelSeeded(id: Int): Event? {
        if (!seeded || state != "idle" || id != callId) return null
        seeded = false
        val n = number
        number = null
        return Event(callId, "idle", n)
    }

    /** Apply a system state change; null when there is nothing new to report. */
    fun update(next: String, reported: String?): Event? {
        val prevState = state
        val prevNumber = number
        // Registering a listener reports "idle" at once: it must not drop a pending dial.
        if (next == "idle" && prevState == "idle") return null
        if (next == "ringing" && prevState != "ringing") callId++
        if (next == "offhook" && prevState == "idle" && !seeded) callId++
        seeded = false
        val n = reported?.takeIf { it.isNotBlank() } ?: number
        state = next
        number = if (next == "idle") null else n
        if (next == prevState && n == prevNumber) return null
        return Event(callId, next, n)
    }
}
