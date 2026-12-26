package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals

class LanesTest {
    private fun volume(
        id: Long,
        number: Double,
        status: String? = null,
        series: String = "The Coast Road",
    ) = Entry(id, "Volume $id", series = series, seriesIndex = number, status = status, timestamp = "$id")

    private fun ids(
        entries: List<Entry>,
        started: List<Started> = emptyList(),
    ) = lanes(entries, started).associate { lined -> lined.lane to lined.books.map { it.id } }

    @Test
    fun theNextUnreadVolumeFollowsTheLastOneRead() {
        val entries =
            listOf(
                volume(1, 1.0),
                volume(2, 2.0, "read"),
                volume(3, 4.0),
                volume(4, 3.0),
                volume(5, 1.0, "read", "Alone"),
                volume(6, 1.0, series = "Not begun"),
            )
        assertEquals(listOf<Long>(4), ids(entries)[Lane.Next])
        assertEquals(listOf<Long>(3), ids(entries, listOf(Started(entries[3], 0.4, 1)))[Lane.Next])
        assertEquals(listOf<Long>(6, 5, 4, 3, 2, 1), ids(entries)[Lane.Added])
    }

    @Test
    fun lanesWithoutBooksAreLeftOut() {
        assertEquals(emptyMap(), ids(emptyList()))
        assertEquals(mapOf(Lane.Added to listOf<Long>(1)), ids(listOf(Entry(1, "The Salt Road"))))
    }

    @Test
    fun onlyBooksThatWaitAreSuggested() {
        val entries =
            listOf(
                Entry(1, "The Salt Road", status = "want", timestamp = "1"),
                Entry(2, "Émile", status = "want", timestamp = "2"),
                Entry(3, "Harbour Walks", status = "read", audiobookId = 3, audio = Audio()),
                Entry(-2, "Songs of the Estuary", audiobookId = 2, audio = Audio()),
            )
        val found = ids(entries, listOf(Started(entries[0], 0.2, 1)))
        assertEquals(listOf<Long>(2), found[Lane.Want])
        assertEquals(listOf<Long>(-2), found[Lane.Audio])
    }
}
