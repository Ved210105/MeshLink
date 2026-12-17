package dev.meshlink.ui.board

import dev.meshlink.ui.theme.MotionStyle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WidgetBoardModelTest {

    @Test
    fun packsFirstFitAndFillsHoles() {
        // L (2x2), S, S, M (2x1) on 4 columns: the smalls sit beside the L, the M fills row 1.
        val spans = listOf(2 to 2, 1 to 1, 1 to 1, 2 to 1)
        val (cells, rows) = packWidgets(spans, 4)
        assertEquals(listOf(0 to 0, 2 to 0, 3 to 0, 2 to 1), cells)
        assertEquals(2, rows)
    }

    @Test
    fun clampsWideWidgetsToNarrowGrids() {
        assertEquals(2 to 2, WidgetSize.EXTRA_LARGE.span(2))
        val (cells, rows) = packWidgets(listOf(WidgetSize.EXTRA_LARGE.span(2), 1 to 1), 2)
        assertEquals(listOf(0 to 0, 0 to 2), cells)
        assertEquals(3, rows)
    }

    @Test
    fun encodeDecodeRoundTrips() {
        val board = WidgetBoardConfig(
            style = WidgetStyle.GRADIENT,
            accent = Hue.TEAL,
            corner = 26f,
            gap = 8f,
            jiggle = Jiggle.WILD,
            fade = FadeSpeed.FAST,
            showTitles = false,
            motion = MotionStyle.BOUNCY,
        ).edit(4) { it.copy(size = WidgetSize.SMALL, accent = Hue.RED, style = WidgetStyle.SOLID) }

        val decoded = WidgetBoardConfig.decode(WidgetBoardConfig.encode(board))
        assertEquals(board, decoded)
    }

    @Test
    fun decodeRejectsForeignTextAndToleratesJunk() {
        assertNull(WidgetBoardConfig.decode("{\"json\":true}"))
        assertNull(WidgetBoardConfig.decode(null))

        val text = "MLW1\ncorner=999\ngap=-4\nmystery=1\nw=3,MESH,LARGE,-,-\nw=bad\nw=9,NOPE,SMALL\n"
        val b = WidgetBoardConfig.decode(text)!!
        assertEquals(WidgetBoardConfig.CORNER_MAX, b.corner)
        assertEquals(WidgetBoardConfig.GAP_MIN, b.gap)
        assertEquals(listOf(WidgetInstance(3, WidgetKind.MESH, WidgetSize.LARGE)), b.widgets)
        assertEquals(4, b.nextId)
    }

    @Test
    fun addRemoveAndReorder() {
        var b = WidgetBoardConfig(widgets = emptyList())
        val ids = (0 until 3).map {
            val (nb, id) = b.add(WidgetKind.CLIPBOARD)
            b = nb
            id!!
        }
        assertEquals(WidgetSize.SMALL, b.widgets.first().size)
        b = b.reorder(listOf(ids[2], ids[0]))
        assertEquals(listOf(ids[2], ids[0], ids[1]), b.widgets.map { it.id })
        b = b.remove(ids[0])
        assertEquals(listOf(ids[2], ids[1]), b.widgets.map { it.id })
    }

    @Test
    fun boardIsCappedAndIdsStayUnique() {
        var b = WidgetBoardConfig(widgets = emptyList())
        repeat(WidgetBoardConfig.MAX_WIDGETS + 5) { b = b.add(WidgetKind.ACTIVITY).first }
        assertEquals(WidgetBoardConfig.MAX_WIDGETS, b.widgets.size)
        assertTrue(b.add(WidgetKind.MESH).second == null)
        assertEquals(b.widgets.size, b.widgets.map { it.id }.toSet().size)
    }

    @Test
    fun hueAndStyleFallBackFromWidgetToBoardToKind() {
        val w = WidgetInstance(1, WidgetKind.NOTIFICATIONS, WidgetSize.MEDIUM)
        val plain = WidgetBoardConfig(widgets = listOf(w))
        assertEquals(Hue.RED, plain.hueOf(w))
        assertEquals(Hue.PINK, plain.copy(accent = Hue.PINK).hueOf(w))
        assertEquals(Hue.GREEN, plain.copy(accent = Hue.PINK).hueOf(w.copy(accent = Hue.GREEN)))
        assertEquals(WidgetStyle.GLASS, plain.styleOf(w))
        assertEquals(WidgetStyle.TINTED, plain.styleOf(w.copy(style = WidgetStyle.TINTED)))
    }
}
