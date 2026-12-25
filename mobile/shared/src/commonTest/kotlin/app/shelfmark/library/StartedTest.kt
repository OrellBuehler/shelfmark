package app.shelfmark.library

import app.shelfmark.reader.Place
import kotlin.test.Test
import kotlin.test.assertEquals

class StartedTest {
    private val entries =
        listOf(
            Entry(1, "The Salt Road", formats = listOf("EPUB")),
            Entry(2, "The Quiet Orchard", formats = listOf("EPUB"), audiobookId = 1, audio = Audio(durationMs = 10_800_000)),
            Entry(3, "Émile", formats = listOf("EPUB"), status = "read"),
            Entry(4, "A Distant Almanac", formats = listOf("FB2")),
            Entry(-2, "Songs of the Estuary", audiobookId = 2, audio = Audio(durationMs = 7_200_000)),
            Entry(6, "Harbour Walks", formats = listOf("PDF")),
        )

    private fun spot(
        fraction: Double,
        at: Long,
    ) = Spot(Place("one", 0.0, fraction), at)

    private fun texts(
        spots: Map<Long, Spot>,
        heard: Map<Long, Heard> = emptyMap(),
    ) = started(entries, spots, heard).map { it.entry.id to it.text }

    @Test
    fun listsTheLastReadFirst() {
        assertEquals(
            listOf(-2L to "1 h left", 6L to "0%", 1L to "42%"),
            texts(mapOf(1L to spot(0.4178, 1), 6L to spot(0.0, 2)), mapOf(2L to Heard(3_600_000, 0.5, 3))),
        )
    }

    @Test
    fun continuesWithWhatCameLast() {
        val heard = mapOf(1L to Heard(2_700_000, 0.25, 5))
        assertEquals(listOf(2L to "2 h 15 min left"), texts(mapOf(2L to spot(0.3, 4)), heard))
        assertEquals(listOf(2L to "30%"), texts(mapOf(2L to spot(0.3, 6)), heard))
    }

    @Test
    fun leavesOutWhatIsFinishedOrCannotBeOpened() {
        assertEquals(
            emptyList(),
            texts(
                mapOf(1L to spot(0.996, 1), 3L to spot(0.5, 1), 4L to spot(0.5, 1), 9L to spot(0.5, 1)),
                mapOf(2L to Heard(0, 0.0, 1)),
            ),
        )
    }
}
