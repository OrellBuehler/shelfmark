package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class VocabularyTest {
    @Test
    fun onlyWordsAreKept() {
        assertEquals("hookah", "hookah".term())
        assertEquals("Lory", " “Lory,” ".term())
        assertEquals("Cheshire Cat", "Cheshire\n  Cat".term())
        assertEquals("don’t", "don’t".term())
        assertEquals("Fuß", "(Fuß)".term())
        for (none in listOf("", "…", "1865", "the poor little thing", "a".repeat(61))) assertNull(none.term())
    }

    @Test
    fun aWordStandsInItsSentence() {
        val sentence = { start: String, end: String -> Vocable("cat", 1, start, end, 0, 0, 0).around.run { "$before|$after" } }
        assertEquals("The | sat", sentence("The", "sat"))
        assertEquals("“|,” it said", sentence("“", ",” it said"))
        assertEquals("|", sentence("", ""))
    }

    @Test
    fun wordsComeBackWhenTheyAreDue() {
        val words = listOf(5L, 3L, 9L).map { Vocable("$it", 1, "", "", 0, 0, it) }
        assertEquals(listOf("3", "5"), words.due(5).map { it.word })
    }
}
