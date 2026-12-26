package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals

class OfflineTest {
    private fun volume(
        id: Long,
        index: Double,
        status: String? = null,
        size: Long = 1,
        file: String? = null,
    ) = Entry(
        id,
        "$id",
        series = "The Coast Road",
        seriesIndex = index,
        formats = listOf("EPUB"),
        size = size,
        status = status,
        file = file,
    )

    private fun Offline.missing(vararg entries: Entry) = missing(entries.toList(), emptyList()).map { it.id }

    @Test
    fun theNextVolumeComesAlong() {
        val first = volume(1, 1.0, "reading")
        val read = volume(2, 2.0, "read")
        assertEquals(listOf(1L, 3L), Offline().missing(volume(4, 4.0), first, read, volume(3, 3.0)))
        assertEquals(listOf(3L), Offline().missing(first.copy(file = "1.epub"), read, volume(3, 3.0)))
    }

    @Test
    fun removedAndLargeBooksStayAway() {
        val first = volume(1, 1.0, "reading")
        assertEquals(listOf(3L), Offline().drop(1).missing(first, volume(3, 3.0)))
        assertEquals(listOf(1L), Offline().drop(1).ask(1).missing(first, volume(3, 3.0, size = 400_000_000)))
        assertEquals(emptyList(), Offline().missing(volume(3, 3.0)))
    }
}
