package app.shelfmark.epub

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class StripTest {
    private val heights = mapOf(-1 to 900, 0 to 1000, 1 to 400, 2 to 1000, 3 to 700)

    private fun strip(indices: IntRange) = Strip(1000).apply { place(indices.associateWith(::page)) }

    private fun page(index: Int) = Page(0u, 0u, 1u, 0u, 0u, 600u, heights.getValue(index).toUInt(), 0u)

    private fun sideways(axis: ScrollDirection) =
        Strip(600, axis).apply {
            place(listOf(500u, 400u, 600u).mapIndexed { index, width -> index to Page(0u, 0u, 1u, 0u, 0u, width, 1000u, 0u) }.toMap())
            offset = 50.0
        }

    private fun Strip.find(
        x: Float,
        y: Float,
    ) = spot(x, y)?.let { Triple(it.index, it.x, it.y) }

    private fun Strip.settle(): Int {
        var frames = 0
        while (!rests && frames < 1000) {
            move(1 / 60.0)
            frames++
        }
        return frames
    }

    @Test
    fun placesPagesBelowEachOther() {
        val strip = strip(-1..2)
        assertEquals(listOf(-900, 0, 1000, 1400), (-1..2).map(strip::top))
        assertEquals(2400, strip.bottom(2))
        assertEquals(listOf(-1, -1, 0, 1, 2, 2), listOf(-2000.0, -1.0, 0.0, 1399.0, 1400.0, 9000.0).map(strip::indexAt))
    }

    @Test
    fun placesPagesBesideEachOther() {
        val right = sideways(ScrollDirection.RIGHT)
        assertEquals(listOf(-50, 450, 850), (0..2).map(right::edge))
        assertEquals(Triple(1, 50f, 70f), right.find(500f, 70f))
        assertEquals(Triple(0, 60f, 70f), right.find(10f, 70f))
        val left = sideways(ScrollDirection.LEFT)
        assertEquals(listOf(150, -250, -850), (0..2).map(left::edge))
        assertEquals(Triple(1, 349f, 70f), left.find(100f, 70f))
        assertEquals(Triple(0, 439f, 70f), left.find(590f, 70f))
        assertEquals(439f, left.line(10f)?.x)
        assertEquals(Triple(0, 20f, 60f), strip(0..0).find(20f, 60f))
    }

    @Test
    fun loadsWhatIsNearTheScreen() {
        val strip = strip(0..0)
        assertEquals(0, strip.missing(0, -9, 9) { false })
        assertEquals(1, strip.missing(0, -9, 9) { it == 0 })
        assertEquals(-1, strip.missing(0, -9, 0) { it == 0 })
        assertNull(strip.missing(0, 0, 0) { it == 0 })
        val more = strip(-1..3)
        assertNull(more.missing(0, -1, 9) { it in -1..2 })
        assertEquals(-2, more.missing(0, -9, 9) { it in -1..2 })
        more.offset = 2100.0
        assertEquals(3, more.missing(2, -9, 9) { it in -1..2 })
        assertFalse(more.isNear(-1))
        assertTrue(more.isNear(0))
    }

    @Test
    fun turnsScrollAlmostAScreen() {
        val strip = strip(0..3)
        strip.turn(forward = true)
        assertTrue(strip.settle() in 10..60)
        assertEquals(850.0, strip.offset, 0.0)
        repeat(2) { strip.turn(forward = true) }
        repeat(2) { strip.turn(forward = false) }
        strip.turn(forward = true)
        strip.settle()
        assertEquals(1700.0, strip.offset, 0.0)
    }

    @Test
    fun turnsWaitForPagesThatAreNotThereYet() {
        val strip = strip(0..0)
        strip.turn(forward = true)
        repeat(30) { strip.move(1 / 60.0) }
        assertEquals(0.0, strip.offset, 0.0)
        assertFalse(strip.rests)
        strip.place((0..2).associateWith(::page))
        strip.settle()
        assertEquals(850.0, strip.offset, 0.0)
    }

    @Test
    fun turnsStartAtTheEndsWithAFrameThatDoesNotMove() {
        val strip = strip(0..3)
        strip.start = 0
        strip.end = 3100
        strip.turn(forward = true)
        strip.move(0.0)
        strip.settle()
        assertEquals(850.0, strip.offset, 0.0)
        strip.offset = 2100.0
        strip.turn(forward = false)
        strip.move(0.0)
        strip.settle()
        assertEquals(1250.0, strip.offset, 0.0)
    }

    @Test
    fun turnsAtTheStartOfAChapterWaitForItsNextPage() {
        val strip = strip(0..0)
        strip.start = 0
        strip.turn(forward = true)
        strip.move(1 / 60.0)
        strip.place((0..2).associateWith(::page))
        strip.settle()
        assertEquals(850.0, strip.offset, 0.0)
    }

    @Test
    fun turnsGoOnAfterAFlingInTheOtherDirection() {
        val strip = strip(0..3)
        strip.start = 0
        strip.offset = 100.0
        strip.fling(-20_000.0)
        strip.turn(forward = true)
        assertTrue(strip.settle() < 100)
        assertEquals(950.0, strip.offset, 0.0)
    }

    @Test
    fun stopsAtTheEnds() {
        val strip = strip(0..3)
        strip.start = 0
        strip.end = 3100
        strip.fling(20_000.0)
        assertTrue(strip.flings)
        assertTrue(strip.settle() < 60)
        assertEquals(2100.0, strip.offset, 0.0)
        assertFalse(strip.canMove(forward = true))
        strip.drag(500.0)
        assertEquals(2100.0, strip.offset, 0.0)
        strip.turn(forward = false)
        strip.finish()
        assertEquals(1250.0, strip.offset, 0.0)
        strip.fling(-20_000.0)
        strip.settle()
        assertEquals(0.0, strip.offset, 0.0)
        assertFalse(strip.canMove(forward = false))
    }

    @Test
    fun flingsSlowDown() {
        val strip = strip(0..3)
        strip.fling(2000.0)
        assertTrue(strip.settle() in 60..200)
        assertEquals(900.0, strip.offset, 60.0)
    }
}
