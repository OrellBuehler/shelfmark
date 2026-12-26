package app.shelfmark.reader

import kotlinx.io.buffered
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.io.files.SystemTemporaryDirectory
import kotlinx.io.writeString
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ShelfTest {
    @Test
    fun theLookOfAnOlderAppIsFound() {
        val folder = Path(SystemTemporaryDirectory, "shelf-${Random.nextLong()}")
        assertEquals(Look(), Shelf(folder.toString()).look())
        val old = """{"size":1.1,"paper":"Dark","engine":"Readium"}"""
        SystemFileSystem.sink(Path(folder, "look.json")).buffered().use { it.writeString(old) }
        assertEquals(Look(1.1, Paper.Dark), Shelf(folder.toString()).look())
    }

    @Test
    fun theGuideIsShownOnce() {
        val folder = Path(SystemTemporaryDirectory, "shelf-${Random.nextLong()}").toString()
        assertTrue(Shelf(folder).needsGuide)
        Shelf(folder).guided()
        assertFalse(Shelf(folder).needsGuide)
    }

    @Test
    fun pagesGetDarkWithThePhoneOrAtSetTimes() {
        fun paper(
            night: Night?,
            dark: Boolean,
            hour: Int,
        ) = Look(night = night).shown(dark, hour * 60).paper
        assertEquals(listOf(Paper.Dark, Paper.Light), listOf(true, false).map { paper(null, it, 12) })
        assertEquals(listOf(Paper.Dark, Paper.Dark, Paper.Light, Paper.Light), listOf(22, 3, 7, 21).map { paper(Night(), true, it) })
        assertEquals(listOf(Paper.Light, Paper.Dark, Paper.Light), listOf(0, 1, 6).map { paper(Night(60, 360), true, it) })
        assertEquals(Paper.Sepia, Look(paper = Paper.Sepia).shown(true, 0).paper)
    }

    @Test
    fun thePageLeavesRoomForItsLastLine() {
        assertEquals(listOf(16.0, 50.0), listOf(0.0, 34.0).map { Look().bottom(it) })
        assertEquals(listOf(40.0, 50.0), listOf(0.0, 34.0).map { Look(footer = Footer.Page).bottom(it) })
    }
}
