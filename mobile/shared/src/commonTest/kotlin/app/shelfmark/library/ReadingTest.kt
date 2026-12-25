package app.shelfmark.library

import app.shelfmark.reader.Place
import kotlin.test.Test
import kotlin.test.assertEquals

class ReadingTest {
    private var clock = 0L
    private val places = mutableListOf<Double>()
    private val reads = mutableListOf<Read>()

    private fun place(
        at: Double,
        href: String = "one.xhtml",
    ) = Place(href, at, at / 10)

    private fun reading(opened: Place? = null) = Reading(opened, { clock }, { place, _ -> places += place.progression }, { reads += it })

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
