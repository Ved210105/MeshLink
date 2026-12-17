package dev.meshlink

import dev.meshlink.clip.adb.LogcatClipWatcher
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LogcatClipWatcherTest {
    @Test
    fun matchesAospAndOneUiClipboardDenial() {
        val line = "E/ClipboardService( 1234): Denying clipboard access to dev.meshlink, application is not in focus"
        assertTrue(LogcatClipWatcher.matchesClipboardDenial(line, "dev.meshlink"))
        assertFalse(LogcatClipWatcher.matchesClipboardDenial(line, "com.other.app"))
        assertFalse(LogcatClipWatcher.matchesClipboardDenial("unrelated log line", "dev.meshlink"))
        // Android 14+ wording ("…dev.meshlink, application is not in focus nor is it a system service…")
        val u = "11-24 20:01:02.345 E/ClipboardService( 1500): Denying clipboard access to dev.meshlink, " +
            "application is not in focus nor is it a system service for user 0"
        assertTrue(LogcatClipWatcher.matchesClipboardDenial(u, "dev.meshlink"))
        assertFalse(LogcatClipWatcher.matchesClipboardDenial(u, "dev.meshlink.other"))
    }
}
