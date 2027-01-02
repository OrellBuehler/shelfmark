package app.shelfmark.library

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals

class WatchShelfTest {
    private val account = MutableStateFlow<Account?>(Account("http://a", 1, "Ada", "t"))
    private var saved: String? = null
    private val songs = Entry(-2, "Songs", audiobookId = 2)

    private fun shelf() = WatchShelf(CoroutineScope(Dispatchers.Unconfined), account, saved, { 1000 }) { saved = it }

    private fun news(
        done: Long,
        books: String,
        owner: String = "http://a 1",
    ) = """{"owner":"$owner","done":$done,"books":{$books}}"""

    @Test
    fun anOrderIsKeptUntilTheWatchHasCarriedItOut() =
        runTest {
            shelf().bring(songs)
            val shelf = shelf()
            assertEquals(mapOf(2L to OnWatch.Waiting), shelf.books.value.states)
            shelf.hear(news(999, ""))
            assertEquals(mapOf(2L to OnWatch.Waiting), shelf.books.value.states)
            shelf.hear(news(1000, ""))
            assertEquals(emptyMap(), shelf.books.value.states)
            assertEquals("[]", saved)
        }

    @Test
    fun theLastOrderCounts() =
        runTest {
            val shelf = shelf()
            shelf.hear(news(5000, "\"2\":\"There\""))
            shelf.remove(songs)
            assertEquals(mapOf(2L to OnWatch.Leaving), shelf.books.value.states)
            shelf.bring(songs)
            assertEquals(mapOf(2L to OnWatch.There), shelf.books.value.states)
            assertEquals("""[{"audiobook":2,"stays":true,"number":5002}]""", shelf.letter.first())
        }

    @Test
    fun oldNewsDontReplaceNewerOnes() =
        runTest {
            val shelf = shelf()
            shelf.hear("""{"owner":"http://a 1","books":{"2":"There"},"at":20}""")
            shelf.hear("""{"owner":"http://a 1","books":{"2":"Coming"},"at":10}""")
            assertEquals(mapOf(2L to OnWatch.There), shelf.books.value.states)
        }

    @Test
    fun theNewsOfAnotherAccountAreIgnored() =
        runTest {
            val shelf = shelf()
            shelf.hear(news(1, "\"2\":\"There\"", owner = "http://a 2"))
            shelf.hear("nonsense")
            assertEquals(emptyMap(), shelf.books.value.states)
            shelf.hear(news(1, "\"2\":\"There\""))
            assertEquals(mapOf(2L to OnWatch.There), shelf.books.value.states)
            account.value = null
            assertEquals(emptyMap(), shelf.books.value.states)
        }
}
