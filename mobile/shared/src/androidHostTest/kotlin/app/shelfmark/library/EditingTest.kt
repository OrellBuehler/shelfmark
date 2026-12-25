package app.shelfmark.library

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.engine.mock.toByteArray
import io.ktor.http.HttpStatusCode
import io.ktor.http.fullPath
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import java.io.File
import java.io.IOException
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

class EditingTest {
    private val folder = createTempDirectory().toFile()
    private val asked = mutableListOf<String>()
    private var refreshed = 0
    private var online = true
    private var refusal: String? = null

    private val server =
        Server(
            HttpClient(
                MockEngine { request ->
                    if (!online) throw IOException("offline")
                    val path = request.url.fullPath
                    asked += path.removePrefix("/api/").removePrefix("rpc/") + " " + request.body.toByteArray().decodeToString()
                    refusal?.let { return@MockEngine respond(it, HttpStatusCode.BadRequest) }
                    respond(
                        when (path) {
                            "/api/rpc/get_book" -> File("../sample/book.json").readText()
                            "/api/rpc/identify" -> MATCHES
                            "/api/rpc/add_books" -> """[{"path":"x","bookId":null,"error":"Already in the library"}]"""
                            else -> if (path.startsWith("/api/uploads")) """{"token":"t1"}""" else "null"
                        },
                    )
                },
            ) { shelfmark("test") },
            "https://books.example.com",
            "token",
        )

    private val tell: suspend (suspend (Server) -> Unit) -> String? = { work ->
        try {
            work(server)
            null
        } catch (refused: Refused) {
            refused.text
        }
    }

    private val editing =
        Editing(Entry(1, "Alice"), tell, { refreshed++ }) { kind, search ->
            listOf("Fantasy", "Fairy tales", "Fables").filter { kind == Kind.Tags && it.startsWith(search, ignoreCase = true) }
        }

    @AfterTest
    fun remove() {
        folder.deleteRecursively()
    }

    private fun open() =
        runBlocking {
            assertNull(editing.open())
            asked.clear()
            editing.saved!!
        }

    @Test
    fun onlyChangedFieldsAreSent() =
        runBlocking {
            val draft = open()
            assertEquals("1865-11-26", draft.published)
            assertEquals("1", draft.number)
            assertEquals("Alice follows a white rabbit down a hole.\n\nNothing is the same & nobody minds.", draft.about)

            assertNull(editing.save(draft))
            assertEquals(emptyList(), asked)

            assertNull(editing.save(draft.copy(title = " Alice ", number = "1,5", published = "1866", tags = draft.tags + "Dreams")))
            assertEquals(
                """update_book {"id":1,"patch":{"title":"Alice","seriesIndex":1.5,"tags":["Fantasy","Classics","Dreams"],""" +
                    """"pubdate":"1866-01-01T00:00:00+00:00"}}""",
                asked.single(),
            )
            assertEquals(1, refreshed)
        }

    @Test
    fun fieldsCanBeEmptied() =
        runBlocking {
            val draft = open()
            assertNull(
                editing.save(draft.copy(series = "", number = "", published = "", publisher = "", about = "Tea < & > time\nnow\n\nEnd")),
            )
            assertEquals(
                """update_book {"id":1,"patch":{"series":"","publisher":"","pubdate":"",""" +
                    """"comments":"<p>Tea &lt; &amp; &gt; time<br>now</p><p>End</p>"}}""",
                asked.single(),
            )
        }

    @Test
    fun mistakesAreFoundBeforeSaving() =
        runBlocking {
            val draft = open()
            assertEquals("The book needs a title.", editing.save(draft.copy(title = " ")))
            assertEquals("The number in the series can't be read.", editing.save(draft.copy(number = "two")))
            val date = "Write the date as a year or as year-month-day, like 1998-04-30."
            assertEquals(date, editing.save(draft.copy(published = "1998-02-30")))
            assertEquals(date, editing.save(draft.copy(published = "last year")))
            assertNull(draft.copy(published = "1998-4").problem)
            assertEquals(emptyList(), asked)
        }

    @Test
    fun aMatchFillsTheGaps() =
        runBlocking {
            val draft = open().copy(publisher = "")
            assertNull(editing.find("Alice", "Lewis Carroll & John Tenniel", ""))
            assertEquals("""identify {"query":{"title":"Alice","authors":["Lewis Carroll","John Tenniel"],"isbn":null}}""", asked.single())
            val match = editing.matches.value!!.single()
            assertEquals("2004 · Penguin · Open Library", match.detail)

            val found = draft.compare(match)
            assertEquals(
                listOf(Topic.Cover, Topic.Title, Topic.Publisher, Topic.Published, Topic.Tags, Topic.Identifiers),
                found.map { it.topic },
            )
            assertEquals(Difference(Topic.Tags, "Fantasy, Classics", "Fantasy, Classics, Children"), found.find { it.topic == Topic.Tags })
            val chosen = found.filter { it.suggested }
            assertEquals(listOf(Topic.Publisher, Topic.Tags, Topic.Identifiers), chosen.map { it.topic })

            val taken = draft.take(match, chosen)
            assertEquals(draft.title, taken.title)
            assertEquals("Penguin", taken.publisher)
            assertEquals("9780141321073", taken.isbn)
            assertNull(taken.cover)

            asked.clear()
            assertNull(editing.save(draft.take(match, found.filter { it.topic == Topic.Cover })))
            assertEquals("""set_cover_from_url {"id":1,"url":"https://covers.example.com/1.jpg"}""", asked.first())
        }

    @Test
    fun namesAreSuggestedAndTakenOnce() {
        val draft = open().add(Topic.Tags, "Fairy tales")
        assertEquals(listOf("Fantasy", "Classics", "Fairy tales"), draft.tags)
        assertEquals(listOf("Fables"), editing.suggest(Topic.Tags, "fa", draft))
        assertEquals(emptyList(), editing.suggest(Topic.Tags, " ", draft))
        assertEquals(listOf("German", "Greek", "Galician"), editing.suggest(Topic.Languages, "g", draft))
        assertEquals(listOf("eng", "deu"), draft.add(Topic.Languages, " german").languages)
        assertEquals(draft, draft.add(Topic.Tags, "fantasy "))
        assertEquals(listOf("Classics", "Fairy tales"), draft.remove(Topic.Tags, "Fantasy").tags)
        assertEquals("Wonderland", draft.add(Topic.Series, "Wonderland").series)
    }

    @Test
    fun aPictureBecomesTheCover() =
        runBlocking {
            val picture = File(folder, "picture.jpg").apply { writeText("picture") }
            val draft = open()
            assertNull(editing.save(draft.copy(cover = picture.path)))
            assertEquals(listOf("uploads?name=cover.jpg picture", """set_cover_from_file {"id":1,"path":"t1"}"""), asked)
            asked.clear()
            assertNull(editing.save(draft.copy(cover = "")))
            assertEquals(listOf("""remove_cover {"id":1}"""), asked)
        }

    @Test
    fun theServerSaysWhatWentWrong() =
        runBlocking {
            val draft = open().copy(title = "Alice")
            refusal = """{"error":"The library is open in another program"}"""
            assertEquals("The library is open in another program", editing.save(draft))
            refusal = "<html>"
            assertEquals("The server reported an error.", editing.save(draft))
            online = false
            assertEquals("The server can't be reached. Check your connection and try again.", editing.save(draft))
            assertEquals(0, refreshed)
        }

    @Test
    fun booksAreAdded() =
        runBlocking {
            val imports = Imports(CoroutineScope(Dispatchers.Default), tell) { refreshed++ }
            val file = File(folder, "book").apply { writeText("words") }
            imports.add(listOf(Upload("Tom & Huck.epub", file.path), Upload("lost.epub", File(folder, "lost").path)))
            val all = imports.all.first { list -> list.all { it.isDone } }
            assertEquals("Already in the library", all[0].problem)
            assertEquals("0 books added", summary(all))
            assertEquals("Adding book 2 of 2", summary(listOf(all[0], Import("next"))))
            assertEquals(listOf("uploads?name=Tom%20%26%20Huck.epub words", """add_books {"paths":["t1"]}"""), asked)
            assertFalse(file.exists())
            assertEquals("The file can't be read.", all[1].problem)
            imports.clear()
            assertEquals(emptyList(), imports.all.value)
        }

    private companion object {
        const val MATCHES =
            """[{"source":"Open Library","coverUrl":"https://covers.example.com/1.jpg","url":null,"metadata":{"title":"Alice in Wonderland",
            "titleSort":null,"authors":[],"authorSort":null,"series":null,"seriesIndex":null,"tags":["Children","fantasy"],
            "publisher":"Penguin","pubdate":"2004-05-01T00:00:00+00:00","languages":["eng"],"identifiers":{"isbn":"9780141321073"},
            "rating":null,"comments":null,"uuid":null}}]"""
    }
}
