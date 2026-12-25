package app.shelfmark.reader

import kotlin.test.Test
import kotlin.test.assertEquals

class SheetsTest {
    @Test
    fun eachPageHasItsPlace() {
        val sheets = Sheets(12)
        assertEquals(List(12) { it }, List(12) { sheets.index(sheets.place(it).totalProgression) })
        assertEquals(listOf(0, 0, 5, 11), listOf(0.0, 0.05, 0.5, 1.0).map(sheets::index))
        assertEquals(Place("3", 0.0, 0.25), sheets.place(2))
        assertEquals(Place("3", 1.0, sheets.place(3).totalProgression), sheets.end(2))
        assertEquals(Place("12", 1.0, 1.0), sheets.end(11))
    }

    @Test
    fun thePagesOfAComicAreInOrder() {
        val names =
            listOf("a/10.jpg", "ComicInfo.xml", "a/9.JPG", "a/2b.png", "a/02a.png", "a/", "__MACOSX/a/._2a.png", "a/cover.webp", "a/1.jpg")
        assertEquals(listOf("a/1.jpg", "a/02a.png", "a/2b.png", "a/9.JPG", "a/10.jpg", "a/cover.webp"), names.comicPages())
    }
}
