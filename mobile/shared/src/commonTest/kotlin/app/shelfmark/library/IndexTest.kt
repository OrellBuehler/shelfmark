package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals

class IndexTest {
    private val index =
        Index(
            listOf(
                Entry(
                    1,
                    "The Salt Road",
                    "Salt Road, The",
                    listOf("Ines Albrecht"),
                    "Albrecht, Ines",
                    "The Coast Road",
                    2.0,
                    timestamp = "3",
                ),
                Entry(2, "Émile", "Émile", listOf("Jürg Zünd"), "Zünd, Jürg", tags = listOf("Children"), timestamp = "1", file = "2.epub"),
                Entry(
                    3,
                    "The Quiet Orchard",
                    "Quiet Orchard, The",
                    listOf("Ines Albrecht"),
                    "Albrecht, Ines",
                    "The Coast Road",
                    1.0,
                    timestamp = "2",
                ),
                Entry(4, "Fables", "Fables", listOf("Aesop"), "Aesop", timestamp = "4"),
            ),
        )

    private fun find(
        search: String = "",
        order: Order = Order.Title,
        downloaded: Boolean = false,
    ) = index.find(Filter(search, order, downloaded)).map { it.id }

    @Test
    fun booksAreSorted() {
        assertEquals(listOf<Long>(4, 1, 3, 2), find(order = Order.Added))
        assertEquals(listOf<Long>(2, 4, 3, 1), find(order = Order.Title))
        assertEquals(listOf<Long>(4, 3, 1, 2), find(order = Order.Author))
        assertEquals(listOf<Long>(3, 1, 2, 4), find(order = Order.Series))
    }

    @Test
    fun everyWordHasToMatchAndAccentsDoNotCount() {
        assertEquals(listOf<Long>(2), find("emile zund"))
        assertEquals(listOf<Long>(2), find("ÉMILE"))
        assertEquals(listOf<Long>(3), find(" albrecht  orch "))
        assertEquals(listOf<Long>(3, 1), find("coast"))
        assertEquals(listOf<Long>(2), find("children"))
        assertEquals(emptyList(), find("aesop orchard"))
    }

    @Test
    fun onlyDownloadedBooksCanBeShown() {
        assertEquals(listOf<Long>(2), find(downloaded = true))
        assertEquals(emptyList(), find("fables", downloaded = true))
    }

    @Test
    fun tagsAreTakenOutOfADescription() {
        val html = "<div><p>One <b>two</b>\n three&nbsp;&amp; four</p><p>Five<br/>&#8220;six&#x201d; &unknown; </p></div>"
        assertEquals("One two three & four\n\nFive\n\n“six” &unknown;", html.withoutTags())
        assertEquals("a < b", "a &lt; b".withoutTags())
    }

    @Test
    fun anAddressWithoutASchemeIsEncrypted() {
        assertEquals("https://books.example.com", " books.example.com/ ".toAddress())
        assertEquals("http://192.168.1.5:8080", "http://192.168.1.5:8080".toAddress())
    }
}
