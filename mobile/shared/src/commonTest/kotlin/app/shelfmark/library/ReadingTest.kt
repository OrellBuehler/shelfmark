package app.shelfmark.library

import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Place
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ReadingTest {
    private var clock = 0L
    private val places = mutableListOf<Double>()
    private val reads = mutableListOf<Read>()

    private fun place(
        at: Double,
        href: String = "one.xhtml",
    ) = Place(href, at, at / 10)

    private fun reading(
        opened: Place? = null,
        pace: Pace = Pace(),
    ) = Reading(opened, { pace }, { clock }, { place, _ -> places += place.progression }, { reads += it })

    @Test
    fun everyPageIsSavedAndTimed() {
        val reading = reading()
        reading.reached(place(0.0))
        clock += 30_000
        reading.reached(place(0.1))
        clock += 2_000
        reading.reached(place(0.2))
        clock += 600_000
        reading.reached(place(0.1))
        assertEquals(listOf(0.1, 0.2, 0.1), places)
        assertEquals(listOf(Read(0, 30, 0.0, 0.01), Read(32_000, 120, 0.02, 0.02)), reads)
    }

    @Test
    fun openingABookIsNotReading() {
        val reading = reading(place(0.55))
        clock += 1_000
        reading.reached(place(0.55))
        clock += 1_000
        reading.reached(place(0.5))
        assertEquals(emptyList(), places)
        clock += 1_000
        reading.reached(place(0.6))
        assertEquals(listOf(0.6), places)
        reading.follow(place(0.25, "two.xhtml"))
        clock += 1_000
        reading.reached(place(0.2, "two.xhtml"))
        assertEquals(listOf(0.6), places)
        reading.reached(place(0.1, "one.xhtml"))
        assertEquals(listOf(0.6), places)
        clock += 10_000
        reading.reached(place(0.0, "one.xhtml"))
        assertEquals(listOf(0.6, 0.0), places)
    }

    @Test
    fun aJumpHasAWayBack() {
        val start = place(0.1)
        val reading = reading(start)
        clock += 20_000
        reading.reached(place(0.2))
        assertNull(reading.back)
        reading.reached(place(0.0, "nine.xhtml").copy(totalProgression = 0.9))
        reading.reached(place(0.5, "nine.xhtml").copy(totalProgression = 0.95))
        assertEquals(place(0.2), reading.back)
        reading.choose(place(0.2))
        assertNull(reading.back)
        reading.leave()
        reading.reached(place(0.25))
        assertEquals(place(0.2), reading.back)
        clock += 20_000
        reading.reached(place(0.3))
        assertEquals(place(0.2), reading.back)
    }

    @Test
    fun theTimeLeftFollowsYourPace() {
        val chapters = listOf(Chapter("One", "one.xhtml", 0, 0.0), Chapter("Two", "two.xhtml", 0, 0.5), Chapter("Note", "note.xhtml", 0))
        assertEquals(Outlook(chapters[0], null, null, null, null), reading().outlook(chapters, 0.1))
        assertNull(reading(pace = Pace(119.0, 0.02)).outlook(chapters, 0.12).bookMinutes)
        assertEquals(Outlook(chapters[0], 38, 88, null, null), reading(pace = Pace(120.0, 0.02)).outlook(chapters, 0.12))
        val fast = reading(pace = Pace(600.0, 1.0, 200))
        assertEquals(Outlook(chapters[1], 5, 5, 101, 200), fast.outlook(chapters, 0.5))
        assertEquals(Outlook(null, null, 5, 101, 200), fast.outlook(emptyList(), 0.5))
    }

    @Test
    fun pagesAreThoseOfTheServer() {
        assertNull(reading().page(0.4))
        val reading = reading(pace = Pace(pages = 200))
        assertEquals(listOf(1, 1, 81, 200, 200), listOf(0.0, 0.004, 80 / 200.0, 0.996, 1.0).map { reading.page(it) })
    }

    @Test
    fun theTimerEndsAfterItsTimeOrTheChapter() {
        val chapters = listOf(Chapter("One", "one.xhtml", 0, 0.0), Chapter("Two", "two.xhtml", 0, 0.5))
        val reading = reading(place(1.0))
        assertFalse(reading.isTimeUp())
        reading.remind(15)
        clock += 15 * 60_000 - 1
        assertFalse(reading.isTimeUp())
        clock += 1
        assertTrue(reading.isTimeUp())
        reading.remindAfterChapter(chapters)
        assertFalse(reading.isTimeUp())
        reading.reached(place(4.9))
        assertFalse(reading.isTimeUp())
        reading.reached(place(5.0))
        assertTrue(reading.isTimeUp())
        reading.forgetReminder()
        assertFalse(reading.isTimeUp())
    }

    @Test
    fun aPauseIsNotReading() {
        val reading = reading(place(0.0))
        reading.reached(place(0.0))
        clock += 10_000
        reading.pause()
        clock += 60_000
        reading.resume()
        clock += 7_000
        reading.pause()
        reading.pause()
        assertEquals(listOf(Read(0, 10, 0.0, 0.0), Read(70_000, 7, 0.0, 0.0)), reads)
    }
}
