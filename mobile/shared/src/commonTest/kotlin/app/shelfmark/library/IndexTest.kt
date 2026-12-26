package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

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
                Entry(4, "Fables", "Fables", listOf("Aesop", "Ada Birk"), "Aesop & Birk, Ada", timestamp = "4"),
            ),
        )

    private val searches = listOf(Search("Short", "tags:short", setOf(1, 4)), Search("New", "date:>2026"))

    private fun find(
        search: String = "",
        order: Order = Order.Title,
        downloaded: Boolean = false,
        pick: Pick? = null,
    ) = index.find(Filter(search, order, downloaded, pick), searches)?.map { it.id }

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
    fun authorsSeriesAndTagsAreCountedAndSorted() {
        val names = index.choices.groupBy({ it.pick.kind }, { "${it.pick.name} ${it.count}" })
        assertEquals(listOf("Aesop 1", "Ines Albrecht 2", "Ada Birk 1", "Jürg Zünd 1"), names[Kind.Authors])
        assertEquals(listOf("The Coast Road 2"), names[Kind.Series])
        assertEquals(listOf("Children 1"), names[Kind.Tags])
    }

    @Test
    fun onlyTheBooksOfAPickAreShown() {
        assertEquals(listOf<Long>(3, 1), find(pick = Pick(Kind.Authors, "Ines Albrecht")))
        assertEquals(emptyList(), find(pick = Pick(Kind.Authors, "Ines")))
        assertEquals(listOf<Long>(3, 1), find(order = Order.Added, pick = Pick(Kind.Series, "The Coast Road")))
        assertEquals(listOf<Long>(2), find(pick = Pick(Kind.Tags, "Children")))
        assertEquals(listOf<Long>(4, 1), find(pick = Pick(Kind.Saved, "Short")))
        assertEquals(listOf<Long>(1), find("salt", pick = Pick(Kind.Saved, "Short")))
        assertNull(find(pick = Pick(Kind.Saved, "New")))
    }

    @Test
    fun aSearchThatWasRemovedHasNoBooks() = assertEquals(emptyList(), find(pick = Pick(Kind.Saved, "Gone")))

    @Test
    fun audiobooksAndStatusesNarrowTheList() {
        val index =
            Index(
                listOf(
                    Entry(1, "The Salt Road", status = "read"),
                    Entry(2, "The Quiet Orchard", audiobookId = 1, audio = Audio(), status = "want"),
                    Entry(3, "Émile", audiobookId = 3, audio = Audio(state = "missing")),
                    Entry(-2, "Songs of the Estuary", audiobookId = 2, audio = Audio()),
                ),
            )

        fun find(filter: Filter) = index.find(filter.copy(order = Order.Title), emptyList())?.map { it.id }
        assertEquals(listOf<Long>(3, 2, 1), find(Filter(scope = Scope.Books)))
        assertEquals(listOf<Long>(-2, 2), find(Filter(scope = Scope.Audiobooks)))
        assertEquals(listOf<Long>(2), find(Filter(scope = Scope.Audiobooks, status = Status.Want)))
        assertEquals(
            listOf(true, true, false),
            listOf(Filter(scope = Scope.Books), Filter(status = Status.Read), Filter()).map { it.narrows },
        )
    }

    @Test
    fun aSeriesShowsItsBooksInOrder() {
        val coast = index.choices.single { it.pick.kind == Kind.Series }
        assertEquals(listOf<Long>(3, 1), coast.books.map { it.id })
        assertEquals("2 books", coast.text)
        assertEquals("3 books · 1 read", coast.copy(count = 3, read = 1).text)
        assertEquals("", Choice(Pick(Kind.Saved, "Short")).text)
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
