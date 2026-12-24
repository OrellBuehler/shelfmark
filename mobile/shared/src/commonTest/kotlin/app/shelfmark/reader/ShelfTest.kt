package app.shelfmark.reader

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import kotlinx.io.files.Path
import kotlinx.io.files.SystemTemporaryDirectory
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ShelfTest {
    private val folder = Path(SystemTemporaryDirectory, "shelf-${Random.nextLong()}").toString()
    private val shelf = Shelf(folder)
    private val book = Book("B", Path(folder, "b.epub").toString())

    @Test
    fun aPlaceAndTheLookAreKept() {
        assertNull(shelf.place(book))
        val place = Place("one.xhtml", 0.25, 0.1)
        shelf.savePlace(book, place)
        shelf.saveLook(Look().larger().copy(paper = Paper.Dark))
        assertEquals(place, Shelf(folder).place(book))
        assertEquals(Look(1.1, Paper.Dark), Shelf(folder).look())
    }

    @Test
    fun placesCanBeSavedAtTheSameTime() =
        runTest {
            withContext(Dispatchers.Default) {
                repeat(200) { launch { shelf.savePlace(book, Place("one.xhtml", it / 200.0, 0.0)) } }
            }
            assertEquals("one.xhtml", shelf.place(book)?.href)
        }
}
