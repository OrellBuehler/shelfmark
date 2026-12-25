package app.shelfmark.library

import app.shelfmark.reader.Place
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class TextTest {
    @Test
    fun aSnippetStartsCloseToTheMatch() {
        val short = Snippet(" they came upon\n a ", "sleeping\r\nGryphon", " lying\tfast asleep")
        assertEquals("they came upon a " to " lying fast asleep", short.before to short.after)
        assertEquals("sleeping Gryphon", short.text)
        val long = Snippet("word ".repeat(40), "", "")
        assertEquals("…" + "word ".repeat(11), long.before)
    }

    @Test
    fun wordsAreLookedUpInTheLanguageOfTheBook() {
        assertEquals("https://de.wikipedia.org/w/index.php?search=gr%C3%BCne%20Br%C3%BCcke", wikipedia(" grüne Brücke ", listOf("deu")))
        assertEquals("https://en.wikipedia.org/w/index.php?search=Gryphon", wikipedia("Gryphon", listOf("und")))
    }

    @Test
    fun aBookmarkBelongsToItsPage() {
        val marks = listOf(0.2, 1.0).map { Marking("$it", 1, Place("one", it, it), "", "", "", null, null, null, "") }

        fun found(
            href: String,
            start: Double,
            end: Double,
        ) = marks.bookmark(Place(href, start, start), end)?.id
        assertEquals("0.2", found("one", 0.2, 0.3))
        assertEquals("0.2", found("one", 0.1, 0.25))
        assertNull(found("one", 0.1, 0.2))
        assertNull(found("one", 0.3, 0.4))
        assertNull(found("two", 0.2, 0.3))
        assertEquals("0.2", found("one", 0.2, 0.0))
        assertEquals("1.0", found("one", 0.9, 1.0))
        assertNull(marks.map { it.copy(ink = Ink.Blue) }.bookmark(Place("one", 0.2, 0.2), 0.3))
    }

    @Test
    fun marksAreExportedByChapter() {
        fun mark(
            text: String,
            chapter: String?,
            note: String? = null,
            ink: Ink? = Ink.Yellow,
        ) = Marking("", 1, null, "", text, "", ink, note, chapter, "")
        val marks =
            listOf(
                mark("First\n words", "One", " Mine "),
                mark("Second", "One"),
                mark("Here", "One", ink = null),
                mark("Third", null),
                mark("Fourth", "Two"),
            )
        val expected = "# Book\n\nAnn, Ben\n\n## One\n\n> First\n> words\n\nMine\n\n> Second\n\n> Third\n\n## Two\n\n> Fourth\n"
        assertEquals(expected, marks.toMarkdown("Book", listOf("Ann", "Ben")))
    }

    @Test
    fun aNoteIsPlainText() {
        assertEquals("One line.\n\nThe next.", "One\r\nline.\r\n\r\nThe next.\n".withoutTags())
        assertEquals("1. See the cat & hat.", Note("<p>1. See the <i>cat</i> &amp; hat.</p>").text)
    }
}
