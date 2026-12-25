package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals

class TextTest {
    @Test
    fun aSnippetStartsCloseToTheMatch() {
        val short = Snippet("they came upon\n a ", " lying\tfast asleep")
        assertEquals("they came upon a " to " lying fast asleep", short.before to short.after)
        val long = Snippet("word ".repeat(40), "")
        assertEquals("…" + "word ".repeat(11), long.before)
    }

    @Test
    fun aNoteIsPlainText() {
        assertEquals("1. See the cat & hat.", Note("<p>1. See the <i>cat</i> &amp; hat.</p>").text)
    }
}
