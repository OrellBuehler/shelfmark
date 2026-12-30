package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals

class HighlightsTest {
    private fun mark(
        id: String,
        created: String = "2026-01-05T10:00:00Z",
        text: String = "so it goes",
        ink: Ink? = Ink.Yellow,
        note: String? = null,
        chapter: String? = null,
        book: Long = 1,
    ) = Marking(id, book, null, "", text, "", ink, note, chapter, created)

    private val entries =
        listOf(
            Entry(1, "The Salt Road", authors = listOf("Ines Albrecht")),
            Entry(2, "Émile", authors = listOf("Jean-Jacques Rousseau")),
            Entry(3, "Harbour Walks"),
            Entry(-2, "Songs of the Estuary", audiobookId = 2, audio = Audio()),
        )

    private fun List<Marked>.ids() = map { book -> book.entry.id to book.marks.map { it.id } }

    @Test
    fun highlightsAndNotesOfAllBooksAreListedWithTheNewestBookFirst() {
        val marks =
            mapOf(
                1L to listOf(mark("a", "2026-03-01T10:00:00Z"), mark("b"), mark("c", ink = null, note = "Here"), mark("d", ink = null)),
                2L to listOf(mark("e", "2026-04-01T10:00:00Z")),
                3L to listOf(mark("f", ink = null)),
                -2L to listOf(mark("g")),
                9L to listOf(mark("h")),
            )
        assertEquals(listOf(2L to listOf("e"), 1L to listOf("a", "b", "c")), highlights(entries, marks).ids())
        assertEquals("4 highlights from 2 books", counted(highlights(entries, marks)))
    }

    @Test
    fun aSearchLooksAtTheTextTheNoteTheChapterAndTheBook() {
        val all =
            highlights(
                entries,
                mapOf(
                    1L to listOf(mark("a", text = "The dunes were quiet"), mark("b", note = "Ask Zoë", chapter = "II. Low Water")),
                    2L to listOf(mark("c", text = "Quiet, they said")),
                ),
            )

        fun find(search: String) = all.matching(search).ids()
        assertEquals(all.ids(), find(" "))
        assertEquals(listOf(1L to listOf("a"), 2L to listOf("c")), find("QUIET"))
        assertEquals(listOf(1L to listOf("b")), find("zoe water"))
        assertEquals(listOf(2L to listOf("c")), find("emile"))
        assertEquals(listOf(1L to listOf("a", "b")), find("albrecht"))
        assertEquals(emptyList(), find("quiet water"))
    }

    @Test
    fun anOldHighlightComesBackEachDay() {
        val today = 20_816L
        assertEquals("2026-12-29", date(today))
        val marks =
            listOf(
                mark("a"),
                mark("b", "2026-11-29T23:00:00Z"),
                mark("c", ""),
                mark("d", "2026-11-30T00:00:00Z"),
                mark("e", ink = null),
                mark("f", text = " "),
            )
        assertEquals(listOf("b", "a", "c", "b", "d", "a"), (0..5).map { marks.ofTheDay(today + it)?.id })
        assertEquals("d", marks.drop(3).ofTheDay(today)?.id)
        assertEquals(null, marks.drop(3).ofTheDay(today - 29))
        assertEquals(null, marks.drop(4).ofTheDay(today))
    }
}
