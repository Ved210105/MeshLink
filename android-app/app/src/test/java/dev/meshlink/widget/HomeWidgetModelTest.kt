package dev.meshlink.widget

import dev.meshlink.core.MeshIpc
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HomeWidgetModelTest {
    private val fmt = HomeTimeFormat { "t" }
    private val now = 1_700_000_000_000L

    @Test
    fun configRoundTripsAndToleratesJunk() {
        val cfg = HomeWidgetConfig(HomeKind.ALERTS, HomeSurface.GRADIENT, HomeHue.TEAL, showTitle = false, hideContent = true)
        assertEquals(cfg, HomeWidgetConfig.decode(cfg.encode()))
        assertEquals(HomeWidgetConfig(HomeKind.MESH), HomeWidgetConfig.decode(HomeWidgetConfig(HomeKind.MESH).encode()))

        val all = mapOf(7 to cfg, 3 to HomeWidgetConfig(HomeKind.CLIPBOARD, hue = HomeHue.PINK))
        assertEquals(all, HomeWidgetConfig.decodeAll(HomeWidgetConfig.encodeAll(all)))

        assertTrue(HomeWidgetConfig.decodeAll("{\"json\":1}").isEmpty())
        assertTrue(HomeWidgetConfig.decodeAll(null).isEmpty())
        val junk = HomeWidgetConfig.decodeAll("MLHW1\nx=MESH\n4=NOPE|GLASS\n5=DEVICES|WEIRD|NOPE\n=\n9\n")
        assertEquals(mapOf(5 to HomeWidgetConfig(HomeKind.DEVICES)), junk)
    }

    @Test
    fun breakpointTableFitsTheSizeMapLimit() {
        for (fs in listOf(0.85f, 1f, 1.3f, 2f)) {
            val t = HomeSpec.table(fs)
            assertTrue("≤ 16 size-mapped layouts", t.size <= 16)
            assertEquals("distinct sizes", t.size, t.map { it.minW to it.minH }.toSet().size)
            t.forEach { assertTrue(it.rows <= it.layout.rowsPerColumn) }
        }
    }

    @Test
    fun picksTheLargestFittingBreakpoint() {
        val t = HomeSpec.table(1f)
        fun pick(w: Float, h: Float) = HomeSpec.pick(t, w, h)

        val oneByOne = pick(57f, 57f)
        assertEquals(HomeLayout.S, oneByOne.layout)
        assertTrue(oneByOne.tiny)
        assertEquals(HomeLayout.S, pick(30f, 30f).layout) // nothing fits → smallest

        val strip = pick(300f, 70f)
        assertEquals(HomeLayout.M, strip.layout)
        assertFalse(strip.secondLine)
        assertTrue(pick(300f, 85f).secondLine)

        val twoByTwo = pick(150f, 160f)
        assertEquals(HomeLayout.L, twoByTwo.layout)
        assertEquals(1, twoByTwo.rows)

        assertEquals(HomeLayout.XL to 2, pick(300f, 170f).let { it.layout to it.rows })
        assertEquals(HomeLayout.XLT to 4, pick(320f, 400f).let { it.layout to it.rows })
        assertEquals(HomeLayout.LT to 4, pick(150f, 320f).let { it.layout to it.rows })

        // Larger text needs more height for the same rows.
        assertTrue(HomeSpec.pick(HomeSpec.table(1.6f), 150f, 160f).rows < twoByTwo.rows)
    }

    @Test
    fun offlineServiceShowsOffEverywhere() {
        HomeKind.entries.forEach { k ->
            val c = HomeContentBuilder.build(HomeWidgetConfig(k), HomeWidgetData.OFF, fmt)
            assertEquals("Off", c.hero)
            assertEquals(HomeTarget.Open(MeshIpc.TAB_HOME), c.target)
            assertTrue(c.rows.isEmpty())
        }
    }

    @Test
    fun everyKindBuildsFromSampleData() {
        val d = HomeWidgetData.sample(now)
        HomeKind.entries.forEach { k ->
            val c = HomeContentBuilder.build(HomeWidgetConfig(k), d, fmt)
            assertTrue("$k hero", c.hero.isNotEmpty())
            assertTrue("$k has an action", c.actions.isNotEmpty())
        }
    }

    @Test
    fun hidePreviewsMasksContentButKeepsStructure() {
        val d = HomeWidgetData.sample(now)
        val clip = HomeContentBuilder.build(HomeWidgetConfig(HomeKind.CLIPBOARD, hideContent = true), d, fmt)
        assertTrue(clip.rows.all { it.title == "Hidden" })
        assertEquals(d.clips.size, clip.rows.size)

        val sms = HomeContentBuilder.build(HomeWidgetConfig(HomeKind.MESSAGES, hideContent = true), d, fmt)
        assertTrue(sms.rows.all { it.subtitle == "Hidden" })
        assertFalse(sms.summary.contains("late"))
    }

    @Test
    fun otpIsActionableButNeverDisplayed() {
        val code = "493817"
        val d = HomeWidgetData(
            running = true,
            notifs = listOf(HomeNotif("Bank", "Sign-in code", "Your code is ready", "Phone", now, code)),
        )
        val c = HomeContentBuilder.build(HomeWidgetConfig(HomeKind.ALERTS), d, fmt)
        assertTrue(c.actions.any { it.target == HomeTarget.CopyOtp(code) })
        val shown = listOf(c.title, c.hero, c.caption, c.summary, c.empty) +
            c.rows.flatMap { listOf(it.title, it.subtitle, it.trailing) } + c.actions.map { it.label }
        assertTrue(shown.none { it.contains(code) })
        assertFalse(c.toString().contains(code))
    }

    @Test
    fun recopyTargetsCarryTheClipHash() {
        val d = HomeWidgetData.sample(now)
        val c = HomeContentBuilder.build(HomeWidgetConfig(HomeKind.CLIPBOARD), d, fmt)
        c.rows.forEachIndexed { i, row -> assertEquals(HomeTarget.Recopy(i, d.clips[i].hash), row.target) }
    }

    @Test
    fun pausedMeshTurnsOrangeAndOffersResume() {
        val d = HomeWidgetData.sample(now).copy(paused = true)
        val c = HomeContentBuilder.build(HomeWidgetConfig(HomeKind.MESH), d, fmt)
        assertEquals(HomeHue.ORANGE, c.hue)
        assertEquals("Paused", c.hero)
        assertTrue(c.actions.any { it.target == HomeTarget.SetPaused(false) })
        assertNull(HomeContentBuilder.build(HomeWidgetConfig(HomeKind.MESH), d.copy(paused = false), fmt).hue)
    }

    @Test
    fun hotspotOffersStopOnlyWhileStartingOrUp() {
        val cfg = HomeWidgetConfig(HomeKind.HOTSPOT)
        fun build(status: String, ssid: String? = null) =
            HomeContentBuilder.build(cfg, HomeWidgetData(running = true, hotspotStatus = status, hotspotSsid = ssid), fmt)

        assertEquals("Off", build("Idle").hero)
        assertEquals(HomeTarget.HotspotStart, build("Idle").actions.first().target)
        // An error is not a running hotspot.
        assertEquals("Off", build("Couldn't start hotspot").hero)
        assertEquals(HomeTarget.HotspotStart, build("Couldn't start hotspot").actions.first().target)
        assertEquals("…", build("Starting Wi-Fi Direct hotspot…").hero)
        assertEquals(HomeTarget.HotspotStop, build("Starting Wi-Fi Direct hotspot…").actions.first().target)
        assertEquals("On", build("Active", "DIRECT-ml").hero)
        assertEquals(HomeTarget.HotspotStop, build("Active", "DIRECT-ml").actions.first().target)
    }

    @Test
    fun formatsTransfersAndCalls() {
        val t = HomeTransfer("a.bin", "Mac", 50, 200, false, "active", now)
        assertEquals("25%", HomeContentBuilder.transferState(t))
        assertEquals("Done", HomeContentBuilder.transferState(t.copy(state = "done")))
        assertEquals("1:05", HomeContentBuilder.duration(65))
        assertEquals("1:01:01", HomeContentBuilder.duration(3661))
    }
}
