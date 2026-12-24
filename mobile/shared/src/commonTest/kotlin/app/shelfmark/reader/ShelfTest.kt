package app.shelfmark.reader

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import kotlinx.io.buffered
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.io.files.SystemTemporaryDirectory
import kotlinx.io.writeString
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ShelfTest {
    private val folder = Path(SystemTemporaryDirectory, "shelf-${Random.nextLong()}").toString()
    private val shelf = Shelf(folder)

    private fun put(name: String) = SystemFileSystem.sink(Path(shelf.pathFor(name))).buffered().use { it.writeString("x") }

    @Test
    fun booksAreListedByTitle() {
        put("b.epub")
        put("some/where/A.EPUB")
        put("c")
        assertEquals(listOf("A", "b", "c"), shelf.books().map { it.title })
    }

    @Test
    fun aPlaceAndTheLookAreKept() {
        put("b.epub")
        val book = shelf.books().single()
        assertNull(shelf.place(book))
        val place = Place("one.xhtml", 0.25, 0.1)
        shelf.savePlace(book, place)
        shelf.saveLook(Look().larger().copy(paper = Paper.Dark))
        assertEquals(place, Shelf(folder).place(book))
        assertEquals(Look(1.1, Paper.Dark), Shelf(folder).look())
        assertEquals(1, shelf.books().size)
    }

    @Test
    fun placesCanBeSavedAtTheSameTime() =
        runTest {
            put("b.epub")
            val book = shelf.books().single()
            withContext(Dispatchers.Default) {
                repeat(200) { launch { shelf.savePlace(book, Place("one.xhtml", it / 200.0, 0.0)) } }
            }
            assertEquals("one.xhtml", shelf.place(book)?.href)
        }
}
