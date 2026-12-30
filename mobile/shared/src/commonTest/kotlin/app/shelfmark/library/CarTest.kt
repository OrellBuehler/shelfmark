@file:OptIn(ExperimentalCoroutinesApi::class)

package app.shelfmark.library

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull

class CarTest {
    private fun book(
        id: Long,
        title: String,
        author: String,
        series: String? = null,
        number: Double = 1.0,
        status: Status? = null,
        saved: Boolean = false,
    ) = Entry(
        -id,
        title,
        authors = listOf(author),
        authorSort = author.split(' ').reversed().joinToString(", "),
        series = series,
        seriesIndex = number,
        audiobookId = id,
        audio = Audio(narrators = listOf("Tom Reyes"), durationMs = 10 * 3_600_000),
        status = status?.sent,
        audioSaved = saved,
    )

    private val all =
        listOf(
            book(1, "The Quiet Orchard", "Ines Albrecht", "The Coast Road", 2.0),
            book(2, "Songs of the Estuary", "Nora Lindqvist", saved = true),
            book(3, "The Salt Road", "Ines Albrecht", "The Coast Road", status = Status.Read),
            Entry(4, "Émile und die Brücke", authors = listOf("Jürg Zünd"), formats = listOf("EPUB")),
        )
    private val heard = mapOf(1L to Heard(9_000_000, 0.25, 20), 2L to Heard(18_000_000, 0.5, 30), 3L to Heard(1000, 0.0, 40))
    private val account = Account("https://books.example", 1, "Ada", "token")

    private fun List<Ride>.titles() = map { it.entry.title }

    @Test
    fun theTabsListOnlyAudiobooks() {
        val library = CarLibrary(all, heard)
        assertEquals(CarTab.entries, library.tabs)
        assertEquals(listOf("Songs of the Estuary", "The Quiet Orchard"), library.started.titles())
        assertEquals(listOf("Songs of the Estuary", "The Quiet Orchard", "The Salt Road"), library.all.titles())
        assertEquals(listOf("Songs of the Estuary"), library.saved.titles())
        assertEquals(
            listOf("Ines Albrecht" to "2 audiobooks", "Nora Lindqvist" to "1 audiobook"),
            library.authors.map { it.name to it.text },
        )
        assertEquals(listOf("The Salt Road", "The Quiet Orchard"), library.authors[0].rides.titles())
    }

    @Test
    fun emptyTabsAreLeftOut() {
        assertEquals(listOf(CarTab.All, CarTab.Authors), CarLibrary(all.take(1), emptyMap()).tabs)
        assertEquals(emptyList(), CarLibrary(all.takeLast(1), emptyMap()).tabs)
    }

    @Test
    fun aRideTellsHowMuchIsLeft() {
        val library = CarLibrary(all, heard)
        assertEquals(listOf("Nora Lindqvist · 5 h left", "Ines Albrecht · 7 h 30 min left", "Ines Albrecht"), library.all.map { it.text })
        assertEquals("Nora Lindqvist · 10 h", CarLibrary(all, emptyMap()).all[0].text)
    }

    @Test
    fun spokenWordsFindAnAudiobook() {
        val library = CarLibrary(all, heard)
        assertEquals("The Quiet Orchard", library.find("the quiet orchard by Ines Albrecht").titles().first())
        assertEquals("The Salt Road", library.find("Salt Road").titles().first())
        assertEquals("Songs of the Estuary", library.find("something from Nora Lindqvist").titles().first())
        assertEquals("Songs of the Estuary", library.find("").titles().first())
        assertEquals(emptyList(), library.find("Moby Dick"))
    }

    @Test
    fun theLibraryIsAwaitedAndFollowed() =
        runTest {
            val entries = MutableStateFlow<List<Entry>?>(null)
            val places = MutableStateFlow(emptyMap<Long, Heard>())
            assertNull(Car(MutableStateFlow(null), entries, places, EmptyCoroutineContext).load())
            val car = Car(MutableStateFlow(account), entries, places, EmptyCoroutineContext)
            val changes = mutableListOf<List<String>?>()
            backgroundScope.launch { car.changes.collect { changes += it?.started?.titles() } }
            backgroundScope.launch { entries.value = all }
            assertNotNull(car.load())
            places.value = heard
            runCurrent()
            places.value = heard + (2L to Heard(18_100_000, 0.51, 50))
            runCurrent()
            assertEquals(
                0.51,
                car
                    .load()
                    ?.started
                    ?.first()
                    ?.fraction,
            )
            places.value = heard + (1L to Heard(9_100_000, 0.26, 60))
            runCurrent()
            assertEquals(
                listOf(listOf("Songs of the Estuary", "The Quiet Orchard"), listOf("The Quiet Orchard", "Songs of the Estuary")),
                changes.takeLast(2),
            )
        }
}
