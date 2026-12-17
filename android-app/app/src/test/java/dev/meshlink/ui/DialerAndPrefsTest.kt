package dev.meshlink.ui

import dev.meshlink.core.MeshIpc
import dev.meshlink.core.MeshPrefs
import dev.meshlink.ui.screens.findDialSuggestions
import dev.meshlink.ui.screens.formatPhoneDisplay
import dev.meshlink.ui.screens.nameMatchesT9
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class DialerAndPrefsTest {

    @Test
    fun formatsPhoneNumbersCleanly() {
        assertEquals("(555) 123-4567", formatPhoneDisplay("5551234567"))
        assertEquals("+1 (555) 123-4567", formatPhoneDisplay("+15551234567"))
        assertEquals("*67#1234", formatPhoneDisplay("*67#1234"))
        assertEquals("+447700900077", formatPhoneDisplay("+447700900077"))
    }

    @Test
    fun matchesContactsAndRecentsByDigitsAndT9() {
        val contacts = listOf(
            ContactUi("Alice Smith", "+1 555-010-2000", "Mobile"),
            ContactUi("Bob Jones", "+1 555-019-9999", "Work"),
        )
        val recents = listOf(
            CallLogUi("Alice Smith", "+1 555-010-2000", "incoming", 42),
            CallLogUi("", "5550148888", "missed", 0),
        )

        // Digit match deduplicates contact + recent with same normalized number
        val byDigits = findDialSuggestions("555010", contacts, recents)
        assertEquals(1, byDigits.size)
        assertEquals("Alice Smith", byDigits[0].name)

        // T9 match: 254 = ALI (Alice)
        assertTrue(nameMatchesT9("Alice Smith", "254"))
        assertFalse(nameMatchesT9("Bob Jones", "254"))
        val byT9 = findDialSuggestions("254", contacts, recents)
        assertEquals(1, byT9.size)
        assertEquals("Alice Smith", byT9[0].name)

        // Recent-only match
        val recentOnly = findDialSuggestions("8888", contacts, recents)
        assertEquals(1, recentOnly.size)
        assertEquals("5550148888", recentOnly[0].number)
    }

    @Test
    fun normalizesThemeMode() {
        assertEquals(MeshPrefs.THEME_LIGHT, MeshPrefs.normalizeTheme("light"))
        assertEquals(MeshPrefs.THEME_DARK, MeshPrefs.normalizeTheme("dark"))
        assertEquals(MeshPrefs.THEME_SYSTEM, MeshPrefs.normalizeTheme("system"))
        assertEquals(MeshPrefs.THEME_SYSTEM, MeshPrefs.normalizeTheme("unknown"))
        assertEquals(MeshPrefs.THEME_SYSTEM, MeshPrefs.normalizeTheme(null))
    }

    @Test
    fun notifIconFileSanitizesAndScopesByDevice() {
        val cache = File("/tmp/meshlink-test-cache")
        val f1 = MeshIpc.notifIconFile(cache, "com.whatsapp", "dev-a")
        val f2 = MeshIpc.notifIconFile(cache, "com.whatsapp", "dev-b")
        assertNotEquals(f1.name, f2.name)
        assertTrue(f1.name.endsWith(".png"))
        assertFalse(f1.name.contains("/"))
    }
}
