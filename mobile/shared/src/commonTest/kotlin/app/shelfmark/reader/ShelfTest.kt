package app.shelfmark.reader

import kotlinx.io.files.Path
import kotlinx.io.files.SystemTemporaryDirectory
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals

class ShelfTest {
    @Test
    fun theLookIsKept() {
        val folder = Path(SystemTemporaryDirectory, "shelf-${Random.nextLong()}").toString()
        assertEquals(Look(), Shelf(folder).look())
        Shelf(folder).saveLook(Look().larger().copy(paper = Paper.Dark))
        assertEquals(Look(1.1, Paper.Dark), Shelf(folder).look())
    }
}
