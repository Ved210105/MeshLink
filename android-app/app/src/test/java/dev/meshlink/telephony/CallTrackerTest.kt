package dev.meshlink.telephony

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CallTrackerTest {
    @Test
    fun dialThatNeverStartsCanBeEnded() {
        val t = CallTracker()
        val id = t.seedOutgoing("99")
        // Android only repeats "idle", or reports nothing at all.
        assertNull(t.update("idle", null))
        assertEquals(CallTracker.Event(id, "idle", "99"), t.cancelSeeded(id))
        assertNull(t.number)
        assertNull("only once", t.cancelSeeded(id))
    }

    @Test
    fun startedCallIsNotEndedByTheTimeout() {
        val t = CallTracker()
        val id = t.seedOutgoing("123")
        assertEquals(CallTracker.Event(id, "offhook", "123"), t.update("offhook", null))
        assertNull(t.cancelSeeded(id))
        assertEquals(CallTracker.Event(id, "idle", "123"), t.update("idle", null))
        assertNull(t.cancelSeeded(id))
    }

    @Test
    fun oldTimeoutDoesNotEndANewerDial() {
        val t = CallTracker()
        val first = t.seedOutgoing("1")
        t.cancelSeeded(first)
        val second = t.seedOutgoing("2")
        assertNull(t.cancelSeeded(first))
        assertEquals(CallTracker.Event(second, "idle", "2"), t.cancelSeeded(second))
    }

    @Test
    fun incomingCallReplacesAPendingDial() {
        val t = CallTracker()
        val id = t.seedOutgoing("1")
        assertEquals(CallTracker.Event(id + 1, "ringing", "555"), t.update("ringing", "555"))
        assertNull(t.cancelSeeded(id + 1))
        assertNull("duplicate", t.update("ringing", "555"))
        assertEquals(CallTracker.Event(id + 1, "offhook", "555"), t.update("offhook", null))
    }
}
