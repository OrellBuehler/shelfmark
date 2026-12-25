package app.shelfmark.epub

import org.junit.Assert.assertEquals
import org.junit.Test

class VoiceTest {
    @Test
    fun splitsLongTextBetweenWords() {
        val text = "one two three four"
        val split = { from: Int, limit: Int -> pieces(text, from, limit).map { text.substring(it.start, it.end) } }
        assertEquals(listOf(text), split(0, 100))
        assertEquals(listOf("one two ", "three ", "four"), split(0, 9))
        assertEquals(listOf("three four"), split(8, 10))
        assertEquals(listOf("on", "e ", "tw", "o ", "th", "re", "e ", "fo", "ur"), split(0, 2))
        assertEquals(emptyList<String>(), split(text.length, 9))
    }

    @Test
    fun writesPronunciationAsMarkup() {
        val text = "A <red> tomato & more"
        val sounds = listOf(Sound(8u, 14u, "t\"m"))
        assertEquals(
            "<speak>A &lt;red&gt; <phoneme alphabet=\"ipa\" ph=\"t&quot;m\">tomato</phoneme> &amp; more</speak>",
            markup(text, sounds, Piece(0, text.length)),
        )
        assertEquals("<speak>mato &amp; more</speak>", markup(text, sounds, Piece(10, text.length)))
    }
}
