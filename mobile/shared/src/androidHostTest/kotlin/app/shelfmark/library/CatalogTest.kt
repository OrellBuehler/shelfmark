package app.shelfmark.library

import app.cash.sqldelight.driver.jdbc.sqlite.JdbcSqliteDriver
import app.shelfmark.api.models.SentListening
import app.shelfmark.library.db.Database
import app.shelfmark.library.db.Listening
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Look
import app.shelfmark.reader.Night
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.Theme
import app.shelfmark.reader.Typeface
import io.ktor.client.engine.mock.respond
import io.ktor.client.engine.mock.toByteArray
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.fullPath
import io.ktor.http.headersOf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.File
import java.io.IOException
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

private const val NOTHING_NEW =
    """{"cursor":"9","more":false,"positions":[],"annotations":[],"statuses":[],"words":[],"listened":[],"books":[],"settings":[],"refused":[]}"""

class CatalogTest {
    private val sample = File("../sample")
    private val alice = File(sample, "Alice's Adventures in Wonderland.epub").readBytes()
    private val folder = createTempDirectory().toFile()
    private val database = "jdbc:sqlite:${File(folder, "library.db")}"
    private val vault =
        object : Vault {
            var text: String? = null

            override fun load() = text

            override fun save(text: String?) {
                this.text = text
            }
        }

    private var clock = 1_798_000_000_000
    private var online = true
    private var unmetered = false
    private var slow = false
    private var old = false
    private var secured = false
    private var token = "a".repeat(64)
    private var session = answer("session")
    private var books = answer("books")
    private var searches = answer("searches")
    private var wishes = "[]"
    private var prefs = """{"reader":{"paper":"sepia"},"appearance":{"theme":"cobalt","mode":"dark","pages":true}}"""
    private var settings = mapOf<String, JsonElement>()
    private var inside: String? = answer("inside")
    private val requests = mutableListOf<String>()
    private val asked = mutableListOf<String>()
    private val sent = mutableListOf<JsonObject>()

    private val http =
        mock { request ->
            if (!online) throw IOException("offline")
            if (slow) delay(300)
            val signedIn = request.headers[HttpHeaders.Cookie] == "shelfmark_session=$token"
            requests += request.url.fullPath
            if (old && request.url.fullPath.startsWith("/api/v1/")) {
                val status = if (signedIn) HttpStatusCode.NotFound else HttpStatusCode.Unauthorized
                return@mock respond("""{"error":"not found"}""", status)
            }
            val path = if (old) request.url.fullPath.replaceFirst("/api/", "/api/v1/") else request.url.fullPath
            when {
                path == "/api/v1/session" -> {
                    respond(session, headers = headersOf(HttpHeaders.ContentType, "application/json"))
                }

                path == "/api/v1/login/app/start" && old -> {
                    respond("""{"error":"sign in first"}""", HttpStatusCode.Unauthorized)
                }

                path == "/api/v1/login/app/start" -> {
                    respond("""{"id":"1d","secret":"5ecret"}""", headers = headersOf(HttpHeaders.ContentType, "application/json"))
                }

                path == "/api/v1/login/app" -> {
                    val login = Json.parseToJsonElement(request.body.toByteArray().decodeToString())
                    if (login == Json.parseToJsonElement("""{"id":"1d","secret":"5ecret","code":"c0de"}""")) {
                        respond("", HttpStatusCode.NoContent, headersOf(HttpHeaders.SetCookie, "shelfmark_session=$token; Path=/"))
                    } else {
                        respond("""{"error":"This took too long. Try again."}""", HttpStatusCode.BadRequest)
                    }
                }

                path == "/api/v1/login" -> {
                    assertEquals("1", request.headers["X-Shelfmark"])
                    val login = request.body.toByteArray().decodeToString()
                    if (secured && "correct horse" in login && "123456" !in login) {
                        respond(
                            """{"error":"Enter the code from your authenticator app","reason":"code"}""",
                            HttpStatusCode.Forbidden,
                            headersOf(HttpHeaders.ContentType, "application/json"),
                        )
                    } else if ("correct horse" in login) {
                        respond(
                            "",
                            HttpStatusCode.NoContent,
                            headersOf(
                                HttpHeaders.SetCookie,
                                "shelfmark_session=$token; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000; Secure",
                            ),
                        )
                    } else {
                        respond("{}", HttpStatusCode.Unauthorized)
                    }
                }

                !signedIn -> {
                    respond("""{"error":"unauthorized"}""", HttpStatusCode.Unauthorized)
                }

                path == "/api/v1/logout" -> {
                    respond("", HttpStatusCode.NoContent)
                }

                path == "/api/v1/rpc/sync" -> {
                    sent += json.parseToJsonElement(request.body.toByteArray().decodeToString()).jsonObject
                    val news = if (sent.last()["cursor"] == null) answer("news") else NOTHING_NEW
                    respond(if (old) news.without("words", "listened", "books", "settings") else news.with(tuned(sent.last())))
                }

                path == "/api/v1/rpc/get_prefs" -> {
                    respond(prefs)
                }

                path == "/api/v1/rpc/set_prefs" -> {
                    val asked = json.parseToJsonElement(request.body.toByteArray().decodeToString()).jsonObject
                    assertEquals(JsonPrimitive("appearance"), asked["key"])
                    prefs = JsonObject(mapOf("appearance" to asked.getValue("value"))).toString()
                    respond("null")
                }

                path == "/api/v1/rpc/saved_searches" -> {
                    respond(searches)
                }

                path == "/api/v1/rpc/search_inside" && inside == null -> {
                    respond("""{"error":"Command search_inside not found"}""", HttpStatusCode.BadRequest)
                }

                path == "/api/v1/rpc/search_inside" -> {
                    asked += request.body.toByteArray().decodeToString()
                    respond(checkNotNull(inside).also { inside = answer("inside") })
                }

                path == "/api/v1/rpc/list_books" && "Coast Road" in request.body.toByteArray().decodeToString() -> {
                    respond(answer("found"))
                }

                path == "/api/v1/rpc/list_books" -> {
                    val tag = "W/\"${books.hashCode()}\""
                    if (request.headers[HttpHeaders.IfNoneMatch] == tag) {
                        respond("", HttpStatusCode.NotModified)
                    } else {
                        respond(books, headers = headersOf(HttpHeaders.ETag, tag))
                    }
                }

                path == "/api/v1/rpc/get_book" -> {
                    respond(answer("book"))
                }

                path == "/api/v1/rpc/reading_stats" -> {
                    assertEquals("""{"offset":60}""", request.body.toByteArray().decodeToString())
                    respond(if (old) answer("stats").without("listened", "audiobooks") else answer("stats"))
                }

                path == "/api/v1/rpc/set_reading_goals" -> {
                    assertEquals("""{"goals":{"secondsDay":2100}}""", request.body.toByteArray().decodeToString())
                    respond("{}")
                }

                path == "/api/v1/rpc/discover_shelves" -> {
                    assertEquals("""{"scope":"ebooks","country":"ch"}""", request.body.toByteArray().decodeToString())
                    respond(answer("ideas"))
                }

                path == "/api/v1/rpc/discover_countries" -> {
                    respond(answer("countries"))
                }

                path == "/api/v1/rpc/discover_shelf" && "awards" in request.body.toByteArray().decodeToString() -> {
                    respond("{}", HttpStatusCode.BadGateway)
                }

                path == "/api/v1/rpc/discover_shelf" || path == "/api/v1/rpc/discover_search" -> {
                    respond(answer("wishes").replace("\"want\"", "null"))
                }

                path == "/api/v1/rpc/wishlist" -> {
                    respond(wishes)
                }

                path == "/api/v1/rpc/wishlist_set" -> {
                    val wish = json.parseToJsonElement(request.body.toByteArray().decodeToString()).jsonObject
                    val tips = json.parseToJsonElement(answer("wishes")).jsonArray.map { it.jsonObject }
                    val tip = tips.first { it["key"] == wish.getValue("item").jsonObject["key"] }
                    wishes = "[${JsonObject(tip + ("mark" to wish.getValue("mark")))}]"
                    respond("null")
                }

                path == "/api/v1/rpc/discover_description" -> {
                    respond("\"A harbour\\r\\nof glass.\"")
                }

                path == "/api/v1/rpc/discover_add" -> {
                    assertEquals("""{"gutenbergId":1}""", request.body.toByteArray().decodeToString())
                    respond("7")
                }

                path == "/api/v1/rpc/kindle_status" -> {
                    respond(devices)
                }

                path == "/api/v1/rpc/kindle_device_files" -> {
                    respond(answer("files").replace("\"removing\": false", "\"removing\": $removing"))
                }

                path == "/api/v1/rpc/kindle_remove_files" -> {
                    val asked = json.parseToJsonElement(request.body.toByteArray().decodeToString()).jsonObject
                    assertEquals("""["manuals/washing-machine.pdf"]""", asked["paths"].toString())
                    removing = asked["remove"].toString()
                    respond("1")
                }

                path.startsWith("/api/v1/rpc/kindle_") -> {
                    changes += path.substringAfterLast('/') + request.body.toByteArray().decodeToString()
                    respond("null")
                }

                path == "/api/v1/rpc/audiobook" -> {
                    val id = json.parseToJsonElement(request.body.toByteArray().decodeToString()).jsonObject["id"].toString()
                    respond(
                        json
                            .parseToJsonElement(answer("audiobooks"))
                            .jsonObject
                            .getValue(id)
                            .toString(),
                    )
                }

                path.startsWith("/api/audiobooks/2/files/") -> {
                    val song = File(sample, "Songs of the Estuary ${path.takeLast(1).toInt() + 1}.m4a").readBytes()
                    val range = request.headers[HttpHeaders.Range]
                    val start = range?.filter { it.isDigit() }?.toInt() ?: 0
                    if (start > 0) continued += start
                    respond(song.drop(start).toByteArray(), if (start == 0) HttpStatusCode.OK else HttpStatusCode.PartialContent)
                }

                path == "/api/v1/books/6/PDF" -> {
                    respond(byteArrayOf(4, 5))
                }

                path == "/api/v1/books/1/EPUB" -> {
                    respond(alice, headers = headersOf(HttpHeaders.ContentLength, "${alice.size}"))
                }

                path.startsWith("/api/v1/covers/1?w=") -> {
                    respond(byteArrayOf(1, 2, 3))
                }

                else -> {
                    respond("""{"error":"not found"}""", HttpStatusCode.NotFound)
                }
            }
        }

    private val opened = mutableListOf<Catalog>()
    private var catalog = open()
    private var devices = answer("devices")
    private var removing = "false"
    private val changes = mutableListOf<String>()
    private val continued = mutableListOf<Int>()

    private fun answer(name: String) = File(sample, "$name.json").readText()

    private fun String.without(vararg names: String): String {
        fun JsonElement.less(): JsonElement =
            when (this) {
                is JsonObject -> JsonObject((this - names.toSet()).mapValues { it.value.less() })
                is JsonArray -> JsonArray(map { it.less() })
                else -> this
            }
        return json.parseToJsonElement(this).less().toString()
    }

    private fun tuned(sent: JsonObject): JsonArray {
        val found = sent["settings"]?.jsonArray.orEmpty().map { it.jsonObject }
        settings += found.associate { it.getValue("name").jsonPrimitive.content to it.getValue("value") }
        return JsonArray(settings.map { (name, value) -> JsonObject(mapOf("name" to JsonPrimitive(name), "value" to value)) })
    }

    private fun String.with(settings: JsonArray) =
        JsonObject(json.parseToJsonElement(this).jsonObject + ("settings" to settings)).toString()

    private fun open(courier: Courier? = null): Catalog {
        val fresh = !File(folder, "library.db").exists()
        val driver = JdbcSqliteDriver(database)
        if (fresh) Database.Schema.create(driver)
        return Catalog(
            driver,
            http,
            vault,
            File(folder, "books").path,
            File(folder, "covers").path,
            "App on Phone",
            "ch",
            { 60 },
            { unmetered },
            { clock },
            courier,
        ).also { opened += it }
    }

    private val saved get() = Database(JdbcSqliteDriver(database)).libraryQueries

    private fun files(name: String) = File(folder, name).list().orEmpty().toList()

    private suspend fun shown(until: (List<Entry>) -> Boolean = { true }) =
        withTimeout(10_000) { catalog.shown.first { it != null && until(it) }.orEmpty() }

    private suspend fun signIn() = catalog.signIn("https://books.example.com/", " admin ", "correct horse")

    private suspend fun downloadAlice() {
        assertNotNull(catalog.download(shown { it.size == 8 }.first { it.id == 1L }))
        shown { all -> all.any { it.file != null } }
    }

    @AfterTest
    fun tidy() {
        runBlocking { opened.forEach { it.close() } }
        folder.deleteRecursively()
    }

    @Test
    fun signingInLoadsTheLibrary() =
        runBlocking<Unit> {
            assertNull(catalog.account.value)
            assertNull(signIn())
            val account = assertNotNull(catalog.account.value)
            assertEquals("https://books.example.com", account.address)
            assertEquals("admin", account.name)
            assertTrue(account.signedIn)
            catalog.show(Filter(order = Order.Title))
            val alice = shown { it.size == 8 && it.first().id == 1L }.first()
            assertEquals("Lewis Carroll", alice.byline)
            assertEquals("Alice #1", alice.place)
            assertEquals("1865", alice.year)
            assertTrue(alice.readable && alice.hasCover)
            assertFalse(shown().first { it.title == "A Distant Almanac" }.readable)
        }

    @Test
    fun signingInAndOutGoOnWhenTheirScreenCloses() =
        runBlocking<Unit> {
            slow = true
            val signingIn = launch(Dispatchers.IO) { signIn() }
            catalog.account.filterNotNull().first()
            signingIn.cancel()
            assertNull(catalog.shown.value)
            shown { it.size == 8 }
            val signingOut = launch(Dispatchers.IO) { catalog.signOut() }
            catalog.account.first { it == null }
            signingOut.cancel()
            withTimeout(10_000) { while ("/api/v1/logout" !in requests) delay(10) }
        }

    @Test
    fun aRefusedSignInSaysWhy() =
        runBlocking<Unit> {
            assertEquals(Problem.WrongLogin, catalog.signIn("books.example.com", "admin", "wrong"))
            session = "<html>Welcome</html>"
            assertEquals(Problem.NotShelfmark, signIn())
            session = """{"authenticated":false,"auth":"proxy","version":"1.0.0","setup":false,"user":null}"""
            assertEquals(Problem.Proxy, signIn())
            session = """{"authenticated":false,"auth":"accounts","version":"1.0.0","setup":true,"user":null}"""
            assertEquals(Problem.NotSetUp, signIn())
            online = false
            assertEquals(Problem.Unreachable, signIn())
            assertNull(catalog.account.value)
        }

    @Test
    fun aSecuredAccountAlsoNeedsACode() =
        runBlocking<Unit> {
            secured = true
            val signIn: suspend (String?) -> Problem? = { catalog.signIn("books.example.com", "admin", "correct horse", it) }
            assertEquals(Problem.NeedsCode, signIn(null))
            assertEquals(Problem.WrongCode, signIn("654321"))
            assertNull(catalog.account.value)
            assertNull(signIn(" 123456 "))
            assertEquals("admin", catalog.account.value?.name)
        }

    @Test
    fun aPasskeySignsInThroughTheBrowser() =
        runBlocking<Unit> {
            assertEquals(Problem.Failed, catalog.finishPasskey("c0de"))
            assertEquals(PasskeyPage("https://books.example.com/app?request=1d", null), catalog.passkeyPage("books.example.com"))
            assertEquals(Problem.Failed, catalog.finishPasskey("wrong"))
            catalog.passkeyPage("books.example.com")
            assertNull(catalog.finishPasskey("c0de"))
            assertEquals("https://books.example.com", catalog.account.value?.address)
            shown { it.size == 8 }
            old = true
            assertEquals(PasskeyPage(null, Problem.Outdated), catalog.passkeyPage("books.example.com"))
        }

    @Test
    fun theLibraryOpensWithoutAConnection() =
        runBlocking<Unit> {
            signIn()
            downloadAlice()
            assertEquals("Alice follows a white rabbit down a hole.\n\nNothing is the same & nobody minds.", catalog.about(1).first())
            catalog.show(Filter(order = Order.Author))
            withTimeout(10_000) { while (saved.setting("order").executeAsOneOrNull() != "Author") delay(10) }
            online = false
            catalog = open()
            val books = shown { it.size == 8 }
            val file = books.first { it.id == 1L }.file
            assertContentEquals(alice, File(assertNotNull(file)).readBytes())
            assertEquals(Problem.Unreachable, catalog.refresh())
            assertEquals(Problem.Unreachable, catalog.problem.value)
            assertEquals(8, shown().size)
            assertTrue(catalog.about(1).first().startsWith("Alice follows"))
            assertEquals(Order.Author, catalog.filter.value.order)
        }

    @Test
    fun booksInProgressAreKeptReady() =
        runBlocking<Unit> {
            suspend fun saved(until: (Set<Long>) -> Boolean) =
                withTimeout(10_000) { catalog.saved.first { all -> until(all.map { it.id }.toSet()) } }
            unmetered = true
            signIn()
            assertEquals(listOf(-2L, 1L, 6L), catalog.started.first { it.isNotEmpty() }.map { it.entry.id })
            assertEquals(listOf(alice.size + 0L, 2L), saved { it == setOf(1L, 6L) }.map { it.size })

            catalog.removeDownload(6)
            catalog.setStatus(assertNotNull(catalog.find(1)), Status.Read)
            shown { all -> all.any { it.state == Status.Read } }
            catalog.refresh()
            saved { it == setOf(1L) }
            clock += 2 * 86_400_000
            catalog = open()
            shown { it.size == 8 }
            catalog.refresh()
            saved { it.isEmpty() }
            assertEquals(2, requests.count { it.startsWith("/api/v1/books/") })
            assertNull(catalog.problem.value)

            catalog.setStatus(assertNotNull(catalog.find(1)), Status.Reading)
            shown { all -> all.any { it.state == Status.Reading } }
            unmetered = false
            catalog.refresh()
            delay(200)
            assertEquals(2, requests.count { it.startsWith("/api/v1/books/") })
        }

    @Test
    fun theThemeIsSharedWithTheWeb() =
        runBlocking<Unit> {
            suspend fun sent(theme: String) = withTimeout(10_000) { while (""""theme":"$theme"""" !in prefs) delay(10) }
            assertEquals(Appearance(), catalog.appearance.value)
            signIn()
            assertEquals(Appearance(Theme.Cobalt, Brightness.Dark), catalog.appearance.value)
            catalog.setAppearance(Appearance(Theme.Paper, Brightness.Dark))
            sent("paper")
            assertEquals("""{"appearance":{"theme":"paper","mode":"dark","pages":true}}""", prefs)

            online = false
            catalog.setAppearance(Appearance(Theme.Eink))
            withTimeout(10_000) { while ("Eink" !in saved.setting("appearance").executeAsOneOrNull().orEmpty()) delay(10) }
            catalog = open()
            assertEquals(Theme.Eink, catalog.appearance.value.theme)
            online = true
            catalog.refresh()
            sent("eink")

            catalog.setAppearance(Appearance(Theme.Amber, shared = false))
            catalog.refresh()
            assertEquals(Theme.Amber, catalog.appearance.value.theme)
            assertTrue("eink" in prefs)
            catalog.signOut()
            assertEquals(Appearance(), catalog.appearance.value)
        }

    @Test
    fun readerSettingsAreSharedBetweenPhones() =
        runBlocking<Unit> {
            File(folder, "books").mkdirs()
            File(folder, "books/look.json").writeText("""{"size":1.3,"engine":"Rust"}""")
            catalog = open()
            assertEquals(1.3, catalog.reader.value.look.size)
            settings = mapOf("reader.font" to JsonPrimitive("Sans"))
            signIn()
            val look = Look(size = 1.3, font = Typeface.Sans)
            assertEquals(look, catalog.reader.value.look)
            assertEquals(JsonPrimitive(1.3), settings["reader.size"])

            online = false
            catalog.setLook(look.copy(paper = Paper.Dark))
            catalog.sync()
            catalog = open()
            assertEquals(look.copy(paper = Paper.Dark), catalog.reader.value.look)
            settings += "reader.size" to JsonPrimitive(0.9)
            online = true
            shown { it.size == 8 }
            catalog.sync()
            assertEquals(look.copy(paper = Paper.Dark, size = 0.9), catalog.reader.value.look)
            assertEquals(JsonPrimitive("Dark"), settings["reader.paper"])
            catalog.sync()
            assertEquals(
                0,
                sent
                    .last()
                    .getValue("settings")
                    .jsonArray.size,
            )

            catalog.shareLook(false)
            catalog.setLook(look.larger())
            catalog.sync()
            assertEquals(JsonPrimitive(0.9), settings["reader.size"])
            assertEquals(1.4, catalog.reader.value.look.size)
            catalog.signOut()
            assertEquals(ReaderSettings(), catalog.reader.value)
        }

    @Test
    fun anOldServerGetsTheReaderSettingsLater() =
        runBlocking<Unit> {
            old = true
            signIn()
            catalog.setLook(Look(slide = false))
            catalog.sync()
            assertFalse(catalog.reader.value.look.slide)
            assertTrue(settings.isEmpty())
            old = false
            catalog = open()
            shown { it.size == 8 }
            catalog.sync()
            assertEquals(mapOf<String, JsonElement>("reader.slide" to JsonPrimitive(false)), settings)
        }

    @Test
    fun aDayWithoutReadingIsNoticed() =
        runBlocking<Unit> {
            signIn()
            assertTrue(catalog.hasReadToday())
            assertNull(catalog.missed())
            catalog.setReminder(DailyReminder(on = true, minute = 1_200))
            withTimeout(10_000) { while (saved.setting("reminder").executeAsOneOrNull() == null) delay(10) }
            clock += 86_400_000
            online = false
            catalog = open()
            assertEquals(DailyReminder(on = true, minute = 1_200), catalog.reminder.value)
            assertEquals("Continue Songs of the Estuary, 1 min left", catalog.missed())
            catalog.reading(2).apply {
                reached(Place("c1.xhtml", 0.0, 0.0))
                reached(Place("c1.xhtml", 0.02, 0.01))
            }
            withTimeout(10_000) { while (!catalog.hasReadToday()) delay(10) }
            catalog.signOut()
            assertEquals(DailyReminder(), catalog.reminder.value)
        }

    @Test
    fun aSavedSearchIsAnsweredByTheServerAndKept() =
        runBlocking<Unit> {
            val coast = Pick(Kind.Saved, "By the coast")
            signIn()
            catalog.choices.first { all -> all.any { it.pick == coast } }
            assertEquals(listOf("Ines Albrecht"), catalog.find(Kind.Authors, " ALB ines").map { it.pick.name })
            assertNull(catalog.load(coast))
            assertEquals(
                setOf(2L, 3L),
                catalog
                    .books(coast)
                    .first { it != null }
                    ?.map { it.id }
                    ?.toSet(),
            )
            online = false
            catalog = open()
            shown { it.size == 8 }
            assertEquals(Problem.Unreachable, catalog.load(coast))
            assertEquals(2, catalog.books(coast).first { it != null }?.size)
            online = true
            searches = "[]"
            assertNull(catalog.refresh())
            assertEquals(emptyList(), catalog.books(coast).first())
            catalog.choices.first { all -> all.isNotEmpty() && all.none { it.pick.kind == Kind.Saved } }
        }

    @Test
    fun aHighlightOverAnotherReplacesIt() =
        runBlocking<Unit> {
            signIn()
            val here = Place("c1.xhtml", 0.02, 0.01)

            suspend fun marks(ready: List<Marking>.() -> Boolean) =
                catalog.marks
                    .map { it[2].orEmpty() }
                    .first { it.ready() }

            val first = catalog.highlight(2, Quote(here, "", "One Arrakis.", "", "One"), emptyList(), Ink.Yellow)
            marks { size == 1 }
            val again = Quote(here, "", "One\n Arrakis.", "", "One")
            assertEquals(first, catalog.highlight(2, again, listOf(first), Ink.Yellow))
            assertEquals(first, catalog.highlight(2, again, listOf(first), Ink.Pink))
            catalog.change(marks { single().ink == Ink.Pink }.single().copy(note = "Sand"))
            assertEquals(first, catalog.highlight(2, again, listOf(first), null))
            assertEquals(listOf(Ink.Pink to "Sand"), marks { single().note == "Sand" }.map { it.ink to it.note })

            val second = catalog.highlight(2, Quote(Place("c1.xhtml", 0.04, 0.02), "", "spice", "", "One"), emptyList(), Ink.Blue)
            val apart = marks { size == 2 }
            catalog.change(apart.last().copy(note = "Worms"))
            marks { last().note == "Worms" }
            val whole = Quote(here, "", "One Arrakis. The spice", "", "One")
            val joined = catalog.highlight(2, whole, listOf(second, first, "gone"), Ink.Green)
            val left = marks { size == 1 }.single()
            assertEquals(joined to whole.text, left.id to left.text)
            assertEquals(Ink.Green to "Sand\n\nWorms", left.ink to left.note)

            sent.clear()
            catalog.sync()
            val told = sent.flatMap { it.getValue("annotations").jsonArray }.map { it.jsonObject }
            val ids = told.groupBy({ it["deleted"] == JsonPrimitive(true) }, { it["id"] })
            assertEquals(setOf(first, second).map { JsonPrimitive(it) }.toSet(), ids[true]?.toSet())
            assertEquals(listOf(JsonPrimitive(joined)), ids[false])
        }

    @Test
    fun highlightsOfAllBooksAreKeptTogetherAndOneComesBackEachDay() =
        runBlocking<Unit> {
            signIn()
            assertEquals("a1", catalog.remembered.first { it != null }?.id)
            val id = catalog.mark(2, Quote(Place("c1.xhtml", 0.02, 0.01), "One Ar", "rakis.", "", "One"), Ink.Yellow)
            val books = catalog.highlights.first { it.size == 2 }
            assertEquals(listOf(2L to listOf(id), 1L to listOf("a1")), books.map { book -> book.entry.id to book.marks.map { it.id } })
            catalog.remove(
                books
                    .last()
                    .marks
                    .single(),
            )
            assertNull(catalog.remembered.first { it == null })
        }

    @Test
    fun readingIsSentAndFollowedOnOtherDevices() =
        runBlocking<Unit> {
            signIn()
            val there = assertNotNull(catalog.spots.value[1])
            assertEquals("Firefox on Linux", there.device)
            assertEquals(0.4, there.place.totalProgression)
            assertNull(there.back)
            val marks = catalog.marks.value.getValue(1)
            assertEquals(listOf("b1" to null, "a1" to Ink.Green), marks.map { it.id to it.ink })
            assertEquals("the poor little thing" to "Mind the baby.", marks[1].text to marks[1].note)
            val song =
                catalog.marks.value
                    .getValue(-2)
                    .single()
            assertEquals(20_000L to "Songs of the Estuary 1", song.position to song.title)
            assertTrue(marks[0].text.startsWith("against the roof"))

            assertEquals(listOf("hookah" to 1L), catalog.words.value.map { it.word to it.book })

            online = false
            val reading = catalog.reading(2)
            reading.reached(Place("c1.xhtml", 0.0, 0.0))
            clock += 60_000
            val here = Place("c1.xhtml", 0.02, 0.01)
            reading.reached(here)
            assertEquals(Ink.Green, catalog.ink)
            val id = catalog.mark(2, Quote(here, "One Ar", "rakis.", "", "One"), Ink.Yellow)
            val mark =
                catalog.marks
                    .first { 2L in it }
                    .getValue(2)
                    .single()
            assertEquals(id to Ink.Yellow, mark.id to catalog.ink)
            val orchard = Playing(assertNotNull(catalog.find(2)), position = 42_000, duration = 60_000)
            catalog.mark(orchard.book, orchard.here, null)
            val heard =
                catalog.marks
                    .first { -1L in it }
                    .getValue(-1)
                    .single()
            assertEquals(Triple(42_000L, "Bookmark", 0.7), Triple(heard.position, heard.title, heard.place?.totalProgression))
            catalog.change(mark.copy(ink = Ink.Blue, note = " Sand\n"))
            catalog.lookedUp(2, Quote(here, "One ", "Arrakis.", " The spice", "One"))
            catalog.lookedUp(2, Quote(here, "", "One Arrakis. The spice", "", "One"))
            val word = catalog.words.first { it.size == 2 }.first()
            assertEquals("Arrakis", word.word)
            assertEquals(listOf("hookah", "Arrakis"), catalog.due().map { it.word })
            catalog.answer(word, known = true)
            reading.setCounts(listOf(Chapter("Two", "c2.xhtml", 0)), 0, on = false)
            catalog.setLook(Look(size = 1.2, night = Night()))
            catalog.sync()
            assertEquals(listOf(mark.copy(ink = Ink.Blue, note = "Sand")), catalog.marks.value[2])
            assertEquals(Spot(here, clock), catalog.spots.value[2])
            catalog = open()
            shown { it.size == 8 }
            assertEquals(setOf(-2L, -1L, 1L, 2L, 6L), catalog.marks.value.keys)
            assertEquals(setOf(1L, 2L, 6L), catalog.spots.value.keys)
            assertEquals(setOf("c2.xhtml Two"), catalog.reading(2).skipped)
            assertEquals(listOf("hookah"), catalog.due().map { it.word })

            online = true
            clock += 5_000
            sent.clear()
            catalog.sync()
            val expected = json.parseToJsonElement(answer("sent")).jsonObject
            val first = sent.single()
            for (part in listOf(
                "sentAt",
                "positions",
                "statuses",
                "books",
                "words",
                "audio",
                "settings",
            )) {
                assertEquals(expected[part], first[part], part)
            }
            val named = { body: JsonObject ->
                listOf("spans", "annotations").map { part ->
                    body.getValue(part).jsonArray.map {
                        it.jsonObject -
                            "id"
                    }
                }
            }
            assertEquals(named(expected), named(first))
            val listening = SentListening("listening", 1, 1_798_000_000_000, 1_798_000_060_000, 42_000.0, 0.7, 60.0)
            assertEquals(expected["listened"], json.encodeToJsonElement(listOf(listening)))
            catalog.sync()
            assertEquals(
                listOf(0, 0, 0, 0),
                listOf("positions", "spans", "annotations", "words").map {
                    sent
                        .last()
                        .getValue(it)
                        .jsonArray.size
                },
            )
            assertEquals(first["device"], sent.last()["device"])
            catalog.remove(mark)
            catalog.sync()
            assertEquals(setOf(-2L, -1L, 1L, 6L), catalog.marks.value.keys)
            val removal =
                sent
                    .last()
                    .getValue("annotations")
                    .jsonArray
                    .single()
                    .jsonObject
            assertEquals(JsonPrimitive(mark.id) to JsonPrimitive(true), removal["id"] to removal["deleted"])
            catalog.remove(word)
            catalog.sync()
            assertEquals(listOf("hookah"), catalog.words.value.map { it.word })
            assertTrue("\"Arrakis\"" in sent.last()["words"].toString() && "\"deleted\":true" in sent.last()["words"].toString())

            val dune = assertNotNull(catalog.entry(2).first())
            assertEquals(Status.Reading, dune.state)
            catalog.rate(dune, 8)
            catalog.setStatus(dune, Status.Read)
            catalog.sync()
            val rated = catalog.entry(2).first()
            assertEquals(Status.Read to 8, rated?.state to rated?.myRating)
            val opinion =
                sent
                    .last()
                    .getValue("statuses")
                    .jsonArray
                    .single()
                    .jsonObject
            assertEquals(listOf("2", "\"read\"", "8"), listOf("book", "status", "rating").map { opinion[it].toString() })
            catalog.rate(dune, null)
            catalog.sync()
            assertEquals(null, catalog.entry(2).first()?.myRating)
            assertEquals(
                listOf(Status.Read),
                catalog.shown
                    .first { it != null }
                    ?.filter { it.id == 2L }
                    ?.map { it.state },
            )
            catalog.show(Filter(status = Status.Read))
            assertEquals(listOf(2L), shown { it.size == 1 }.map { it.id })
            catalog.show(Filter())

            val alice = catalog.reading(1)
            alice.reached(Place("one.xhtml", 0.0, 0.0))
            catalog.sync()
            assertEquals(there, catalog.spots.value[1])
            alice.reached(Place("one.xhtml", 0.5, 0.1))
            catalog.sync()
            assertEquals(Spot(Place("one.xhtml", 0.5, 0.1), clock), catalog.spots.value[1])
            assertEquals(Outlook(null, null, 120, 81, 200), alice.outlook(emptyList(), 0.4))
            clock += 60_000
            alice.reached(Place("one.xhtml", 0.6, 0.11))
            catalog.sync()
            assertEquals(110, alice.outlook(emptyList(), 0.4).bookMinutes)
            assertEquals(JsonArray(listOf(JsonPrimitive(1))), sent.last()["books"])
        }

    @Test
    fun aPdfIsReadPageByPage() =
        runBlocking<Unit> {
            signIn()
            val walks = shown { it.size == 8 }.first { it.id == 6L }
            assertEquals("PDF" to "CBZ", walks.format to catalog.find(7)?.format)
            assertEquals(Place("3", 0.0, 0.25), catalog.spots.value[6]?.place)
            assertEquals(
                "6",
                catalog.marks.value
                    .getValue(6)
                    .single()
                    .place
                    ?.href,
            )
            val file = assertNotNull(catalog.download(walks))
            assertTrue(file.endsWith("6.pdf"))

            val reading = catalog.reading(6)
            reading.count(12)
            reading.resume()
            clock += 60_000
            reading.reached(Place("4", 0.0, 4 / 12.0))
            catalog.mark(6, Quote(Place("4", 0.0, 4 / 12.0), "", "", "", null), null)
            catalog.sync()

            fun part(name: String) =
                sent
                    .last()
                    .getValue(name)
                    .jsonArray
                    .single()
                    .jsonObject
            assertEquals(listOf("\"PDF\"", "4"), listOf("format", "page").map { part("positions")[it].toString() })
            assertNull(part("positions")["locator"])
            assertEquals("12", part("spans")["pages"].toString())
            assertEquals("\"epubcfi(/6/8)\"", part("annotations")["cfi"].toString())
            assertEquals(Outlook(null, null, null, 4, 12), reading.outlook(emptyList(), 4 / 12.0))

            catalog.removeDownload(6)
            assertEquals(emptyList(), files("books"))
            assertNull(catalog.find(6)?.file)
        }

    @Test
    fun anAudiobookIsSavedAndItsPlaceIsShared() =
        runBlocking<Unit> {
            signIn()
            val songs = shown { it.size == 8 }.first { it.isAudiobook }
            assertEquals(listOf(-2L, 2L), shown().filter { it.playable }.map { it.id }.sorted())
            catalog.show(Filter(scope = Scope.Audiobooks, search = "reyes"))
            assertEquals(listOf(-2L), shown { it.size == 1 }.map { it.id })
            catalog.show(Filter())
            assertEquals("Two walks along the water, told in sound.", catalog.about(-2).first())
            assertEquals(42_000, catalog.heard.value[2]?.position)

            catalog.downloadAudio(songs)
            shown { all -> all.any { it.audioSaved } }
            assertEquals(2, files("books").size)
            online = false
            catalog = open()
            val saved = shown { it.size == 8 }.first { it.isAudiobook }
            assertTrue(saved.audioSaved)
            assertEquals(42_000, catalog.heard.value[2]?.position)
            online = true
            catalog.show(Filter(downloaded = true))
            assertEquals(listOf(-2L), shown { it.size == 1 }.map { it.id })
            catalog.removeAudio(saved)
            assertEquals(emptyList(), files("books"))
        }

    @Test
    fun aCutDownloadGoesOnWhereItStopped() =
        runBlocking<Unit> {
            signIn()
            val songs = shown { it.size == 8 }.first { it.isAudiobook }
            val second = File(sample, "Songs of the Estuary 2.m4a").readBytes()
            catalog.downloadAudio(songs)
            catalog.cancelDownload(songs.audioKey)
            withTimeout(10_000) { catalog.downloads.first { it.isEmpty() } }
            catalog.downloadAudio(songs)
            shown { all -> all.any { it.audioSaved } }
            assertEquals(emptyList(), continued)
            catalog.removeAudio(songs)
            assertEquals(emptyList(), files("books"))

            File(folder, "books/audio-2-1-${second.size}.m4a.part").writeBytes(second.copyOf(1000))
            shown { all -> all.none { it.audioSaved } }
            catalog.downloadAudio(songs)
            shown { all -> all.any { it.audioSaved } }
            assertEquals(listOf(1000), continued)
            assertContentEquals(second, File(folder, "books/audio-2-1-${second.size}.m4a").readBytes())
        }

    @Test
    fun aDownloadOnTheWatchIsFinishedAfterTheAppWasClosed() =
        runBlocking<Unit> {
            signIn()
            val courier = Messenger()
            catalog = open(courier)
            catalog.downloadAudio(shown { it.size == 8 }.first { it.isAudiobook })
            val pieces = withTimeout(10_000) { courier.asked.first { it.isNotEmpty() } }
            assertEquals("https://books.example.com/api/audiobooks/2/files/0", pieces.first().url)
            assertEquals(0.5f, assertNotNull(catalog.downloads.value[-2]), 0.01f)
            catalog.close()

            online = false
            courier.asked.value = emptyList()
            catalog = open(courier)
            withTimeout(10_000) { courier.asked.first { it.isNotEmpty() } }
            pieces.forEach { File(folder, "books/${it.name}").writeBytes(ByteArray(it.size.toInt())) }
            shown { all -> all.any { it.audioSaved } }
            catalog.settleDownloads()
            assertEquals(emptyMap(), catalog.downloads.value)

            catalog.removeAudio(shown().first { it.isAudiobook })
            assertEquals(listOf("audio-2-"), courier.forgotten)
            assertEquals(emptyList(), files("books"))
        }

    @Test
    fun theIPhoneChoosesTheAudiobooksOfTheWatch() =
        runBlocking<Unit> {
            signIn()
            val phone = catalog
            val songs = shown { it.size == 8 }.first { it.isAudiobook }
            val orchard = shown().first { it.id == 2L }

            suspend fun tell(until: Map<Long, OnWatch>) =
                withTimeout(10_000) {
                    phone.watch.hear(catalog.news.first { json.decodeFromString<WatchNews>(it).books == until })
                    phone.watch.books.first { it.states == until }
                }
            val courier = Messenger()
            catalog = open(courier)
            shown { it.size == 8 }
            tell(emptyMap())

            phone.watch.bring(songs)
            clock += 1000
            phone.watch.bring(orchard)
            assertEquals(
                mapOf(2L to OnWatch.Waiting, 1L to OnWatch.Waiting),
                phone.watch.books
                    .map { it.states }
                    .first { it.size == 2 },
            )
            online = false
            catalog.carry(phone.watch.letter.first())
            tell(mapOf(1L to OnWatch.Waiting, 2L to OnWatch.Waiting))
            assertEquals("[]", phone.watch.letter.first())

            online = true
            catalog.refresh()
            tell(mapOf(1L to OnWatch.Coming, 2L to OnWatch.Coming))
            courier.deliver(files = 3)
            tell(mapOf(1L to OnWatch.There, 2L to OnWatch.There))

            phone.watch.remove(songs)
            assertEquals(
                OnWatch.Leaving,
                phone.watch.books
                    .map { it.state(songs) }
                    .first { it != OnWatch.There },
            )
            val letter = phone.watch.letter.first()
            catalog.carry(letter)
            tell(mapOf(1L to OnWatch.There))
            assertEquals(1, files("books").size)

            catalog.downloadAudio(songs)
            courier.deliver(files = 2)
            shown { all -> all.count { it.audioSaved } == 2 }
            catalog.carry(letter)
            assertEquals(2, shown().count { it.audioSaved })
            assertEquals(mapOf(1L to OnWatch.There, 2L to OnWatch.There), catalog.carried.first().states)
        }

    @Test
    fun aFullWatchTellsThatADownloadFailed() =
        runBlocking<Unit> {
            signIn()
            val phone = catalog
            val songs = shown { it.size == 8 }.first { it.isAudiobook }
            val courier = Messenger(room = 200_100_000)
            catalog = open(courier)
            shown { it.size == 8 }
            assertFalse(catalog.hasRoom(songs))
            phone.watch.bring(songs)
            catalog.carry(phone.watch.letter.first())
            assertEquals(mapOf(2L to OnWatch.Failed), catalog.carried.first().states)
            assertEquals(emptyMap(), catalog.downloads.value)

            courier.room = null
            clock += 1000
            phone.watch.bring(songs)
            catalog.carry(phone.watch.letter.first())
            courier.deliver(files = 2)
            withTimeout(10_000) { catalog.carried.first { it.states == mapOf(2L to OnWatch.There) } }
        }

    private inner class Messenger(
        var room: Long? = null,
    ) : Courier {
        val asked = MutableStateFlow(emptyList<Piece>())
        val forgotten = mutableListOf<String>()

        override suspend fun bring(
            pieces: List<Piece>,
            cookie: String,
            onProgress: (Long) -> Unit,
        ) {
            assertEquals("shelfmark_session=$token", cookie)
            onProgress(pieces.first().size)
            asked.update { it + pieces }
            pieces.forEach { piece -> while (piece.name !in files("books")) delay(10) }
        }

        suspend fun deliver(files: Int) {
            val pieces = withTimeout(10_000) { asked.first { it.size == files } }
            asked.value = emptyList()
            pieces.forEach { File(folder, "books/${it.name}").writeBytes(ByteArray(it.size.toInt())) }
        }

        override fun forget(prefix: String) {
            forgotten += prefix
        }

        override fun room() = room
    }

    @Test
    fun theWatchFollowsTheSignInOfThePhone() =
        runBlocking<Unit> {
            assertNull(catalog.handover())
            signIn()
            val handover = assertNotNull(catalog.handover())
            catalog.signOut()

            catalog.follow(handover)
            downloadAlice()
            val before = token
            token = "b".repeat(64)
            assertEquals(Problem.SignedOut, catalog.refresh())
            catalog.follow(handover.replace(before, token))
            assertTrue(assertNotNull(catalog.account.value).signedIn)
            assertNull(catalog.refresh())
            assertNotNull(shown().first { it.id == 1L }.file)

            catalog.follow("")
            assertNull(catalog.account.value)
            assertNull(vault.text)
            assertEquals(emptyList(), files("books"))
        }

    @Test
    fun statisticsStayWithoutAConnection() =
        runBlocking<Unit> {
            signIn()
            assertNull(catalog.stats.value)
            assertNull(catalog.refreshStats())
            val stats = assertNotNull(catalog.stats.value)
            assertEquals(listOf("30 min", "Off", "5 days", "Off", "12 books"), stats.aims.map { it.text })
            assertEquals(listOf("13 min", "11 pages", "1 day", "13 min", "1 book"), stats.aims.map { it.doneText })
            assertEquals("2 min", stats.totals.first { it.name == "Time listened" }.value)
            assertNull(catalog.setGoals(listOf(stats.aims.first().more())))
            online = false
            catalog = open()
            assertEquals(stats, catalog.stats.filterNotNull().first())
            assertEquals(Problem.Unreachable, catalog.refreshStats())
            catalog.signOut()
            assertNull(catalog.stats.value)
        }

    @Test
    fun aWidgetShowsWhatWasReadSinceTheServerCounted() =
        runBlocking<Unit> {
            assertEquals(Glimpse(false, null, null, tallies(null, emptyList(), clock / 86_400_000), Appearance()), catalog.glimpse())
            clock = 20_811 * 86_400_000L + 72_000_000
            signIn()
            catalog.freshen()
            val seen = catalog.glimpse()
            assertEquals("Songs of the Estuary", seen.book?.entry?.title)
            assertEquals("1 min left", seen.detail)
            assertEquals(listOf("13 min", "0 min", "0 min"), seen.days.map { it.time })
            assertEquals(listOf("1 day in a row", "1 day in a row", null), seen.days.map { it.row })

            requests.clear()
            catalog.freshen()
            assertTrue(requests.isEmpty())
            val reading = catalog.reading(2)
            reading.reached(Place("c1.xhtml", 0.0, 0.0))
            clock += 60_000
            reading.reached(Place("c1.xhtml", 0.02, 0.01))
            assertEquals("The Quiet Orchard" to "14 min", catalog.glimpse().let { it.book?.entry?.title to it.days.first().time })
            catalog.sync()
            assertEquals(
                "14 min",
                catalog
                    .glimpse()
                    .days
                    .first()
                    .time,
            )

            val listening = Listening("one", 1, clock, clock, 60, 60_000, 0.1)
            val today =
                suspend {
                    catalog
                        .glimpse()
                        .days
                        .first()
                        .seconds
                }
            val before = today()
            saved.setListening(listening)
            assertEquals(before + 60, today())
            catalog.sync()
            assertEquals(before + 60, today())
            saved.setListening(listening.copy(at = clock + 1, seconds = 150))
            assertEquals(before + 150, today())
            catalog.refreshStats()
            val counted = today()
            saved.setListening(listening.copy(at = clock + 2, seconds = 180))
            assertEquals(counted + 30, today())

            clock += 86_400_000
            assertEquals(listOf(0L to 1, 0L to 0, 0L to 0), catalog.glimpse().days.map { it.seconds to it.streak })
            catalog.signOut()
            assertNull(catalog.glimpse().book)
        }

    @Test
    fun aServerWithoutVersionsStillWorksAndGetsTheRestOnceItIsUpdated() =
        runBlocking<Unit> {
            old = true
            assertNull(signIn())
            shown { it.size == 8 }
            assertEquals("https://books.example.com", catalog.account.value?.address)
            assertEquals(Problem.WrongLogin, catalog.signIn("https://books.example.com", "admin", "wrong"))
            assertNull(catalog.refreshStats())
            assertTrue(assertNotNull(catalog.stats.value).totals.none { it.name == "Time listened" })
            assertTrue(catalog.words.value.isEmpty())

            requests.clear()
            catalog.lookedUp(2, Quote(Place("a.xhtml", 0.5, 0.5), "One ", "Arrakis.", " The spice", "One"))
            catalog.words.first { it.size == 1 }
            catalog.sync()
            assertTrue(requests.none { it.startsWith("/api/v1/") })
            assertTrue("Arrakis" in sent.last()["words"].toString())

            old = false
            catalog = open()
            catalog.account.filterNotNull().first()
            shown()
            catalog.sync()
            assertTrue("Arrakis" in sent.last()["words"].toString())
            assertTrue("/api/v1/rpc/sync" in requests)
            catalog.sync()
            assertEquals("[]", sent.last()["words"].toString())
        }

    @Test
    fun theVersionOfTheServerIsKeptAndChecked() =
        runBlocking {
            assertNull(catalog.serverVersion.value)
            catalog.checkServer()
            signIn()
            assertEquals("1.0.0", catalog.serverVersion.value)

            session = session.replace("1.0.0", "2.0.0")
            catalog.checkServer()
            assertEquals("2.0.0", catalog.serverVersion.value)

            online = false
            catalog = open()
            catalog.checkServer()
            assertEquals("2.0.0", catalog.serverVersion.value)
            catalog.signOut()
            assertNull(catalog.serverVersion.value)
        }

    @Test
    fun aSentenceIsFoundInsideTheBooks() =
        runBlocking<Unit> {
            signIn()
            val inside = catalog.inside
            inside.search(" the tide ")
            val found = assertNotNull(inside.found.value)
            assertEquals(listOf("""{"query":"the tide","limit":100}"""), asked)
            assertEquals("the tide", found.search)
            assertEquals(listOf(1L, 6L), found.volumes.map { it.entry.id })
            val (alice, walks) = found.volumes.map { it.passages.first() }
            assertEquals("CHAPTER X. The Lobster Quadrille", alice.quote.chapter)
            assertEquals("the tide", alice.quote.text)
            assertTrue(alice.quote.before.endsWith("Shark, But, when "))
            assertTrue(
                alice.quote.place.href
                    .endsWith("10.htm.xhtml"),
            )
            assertEquals(listOf(null, 1), listOf(alice.page, walks.page))
            assertEquals("1", walks.quote.place.href)
            assertEquals(1L, catalog.find(found.volumes.first())?.id)

            inside.search("the tide")
            assertEquals(1, asked.size)

            this@CatalogTest.inside = answer("inside").replace("\"left\": 0", "\"left\": 2")
            val searching = launch { inside.search("tides") }
            withTimeout(10_000) { assertEquals(2, inside.found.first { it?.search == "tides" }?.left) }
            withTimeout(10_000) { assertEquals(0, inside.found.first { it?.left == 0 }?.left) }
            searching.join()
            assertEquals(3, asked.size)

            online = false
            inside.search("ebb")
            assertEquals(Problem.Unreachable, inside.found.value?.problem)
            online = true
            this@CatalogTest.inside = null
            inside.search("ebb")
            assertEquals(Problem.Outdated, inside.found.value?.problem)
            inside.search(" ")
            assertNull(inside.found.value)
        }

    @Test
    fun suggestionsBecomeWishes() =
        runBlocking<Unit> {
            signIn()
            val discover = catalog.discover
            assertNull(discover.refresh())
            val ideas = assertNotNull(discover.ideas.value)
            assertEquals(listOf(5, 4), listOf(true, false).map { personal -> ideas.count { it.isPersonal == personal } })
            assertEquals(
                "Switzerland",
                discover.countries.value
                    .find { it.code == discover.country.value }
                    ?.name,
            )
            discover.load(ideas.first())

            fun tips() =
                assertNotNull(
                    discover.ideas.value
                        ?.first()
                        ?.tips,
                )
            val (fires, harbour, ferry) = tips()
            assertEquals("The Coast Road #3", fires.place)
            assertEquals("A family across three winters on a coast.\n\nThe coast is slowly changing.", discover.text(fires))
            assertEquals("A harbour of glass.", discover.text(harbour))
            assertTrue(fires.isAudiobook && ferry.isFree)

            assertNull(discover.mark(fires, Wish.Hidden))
            assertEquals(listOf(harbour, ferry), tips())
            assertNull(discover.mark(harbour, Wish.Wanted))
            assertEquals(Wish.Wanted, discover.tip(harbour.key)?.wish)
            assertEquals(listOf("Glass Harbour"), discover.wishes.value.map { it.title })
            assertNull(discover.add(ferry))
            assertEquals(7, discover.tip(ferry.key)?.owned)

            discover.load(ideas.first { it.id == "awards" })
            val awards = discover.ideas.value?.first { it.id == "awards" }
            assertEquals(Problem.Failed to null, awards?.problem to awards?.tips)
            assertNull(catalog.problem.value)

            discover.search("  glass ")
            assertEquals("glass" to 3, discover.found.value?.let { it.search to it.tips?.size })
            discover.search("g")
            assertNull(discover.found.value)

            online = false
            assertEquals(Problem.Unreachable, discover.mark(harbour.copy(mark = "want"), null))
            assertEquals(Wish.Wanted, discover.tip(harbour.key)?.wish)
            catalog = open()
            assertEquals(
                listOf("Glass Harbour"),
                catalog.discover.wishes
                    .first { it.isNotEmpty() }
                    .map { it.title },
            )
            catalog.signOut()
            assertEquals(emptyList(), catalog.discover.wishes.value)
        }

    @Test
    fun booksGoToDevices() =
        runBlocking<Unit> {
            signIn()
            val books = shown { it.size == 8 }
            val kindle = catalog.devices
            val reader = assertNotNull(kindle.readers.value).single()
            assertEquals("Keeps 5 unread books on it, in The Coast Road or by Marek Lund", reader.sends)
            assertEquals(
                listOf("KindlePaperWhite5", "82%", "20.2 GB free of 23.7 GB", "2 new, 1 removed"),
                reader.facts.map { it.value },
            )

            fun parcel(id: Long) = kindle.parcels(books.first { it.id == id }, listOf(reader), kindle.parcels.value).single()
            assertEquals(Delivery.Absent, parcel(1).state)
            assertEquals("Waiting for the next sync", parcel(5).text)
            val sent = { target: String, search: String -> kindle.sent(target, search, kindle.parcels.value).map { it.title to it.byline } }
            assertEquals(listOf("A Distant Almanac" to "Marek Lund, Ada Birk"), sent(reader.target, "birk ALMA"))
            assertEquals(emptyList(), sent(reader.target, "orchard") + sent("email", ""))
            assertNull(kindle.move(parcel(1)))
            assertNull(kindle.move(parcel(5)))
            devices = devices.replace("\"onDevice\": false", "\"onDevice\": true")
            kindle.refresh()
            assertNull(kindle.move(parcel(5)))
            assertNull(kindle.setAuto(reader, false))
            assertEquals(
                listOf(
                    """kindle_send{"ids":[1],"target":"device:1"}""",
                    """kindle_remove{"target":"device:1","bookId":5}""",
                    """kindle_remove_from_device{"target":"device:1","bookId":5}""",
                    """kindle_set_auto{"target":"device:1","auto":false}""",
                ),
                changes,
            )

            assertNull(kindle.open(reader.target))
            val folder = assertNotNull(kindle.folder.value)
            assertEquals(listOf("The Quiet Orchard"), folder.find("quiet ines", false)?.map { it.name })
            val manual = assertNotNull(folder.find("", true)).single()
            assertEquals("washing-machine.pdf" to "5.2 MB · manuals/washing-machine.pdf", manual.name to manual.facts)
            assertEquals("Remove washing-machine.pdf?", kindle.removal(listOf(manual)).name)
            assertEquals(
                "They are deleted from the device at its next sync. 1 of them is not in your library, so this may be the only copy.",
                kindle.removal(folder.find("", false).orEmpty()).value,
            )
            assertNull(kindle.setRemoving(reader.target, listOf(manual), true))
            assertTrue(
                kindle.folder.value
                    ?.find("", true)
                    ?.single()
                    ?.removing == true,
            )

            online = false
            assertEquals(Problem.Unreachable, kindle.setRemoveFinished(reader, false))
            assertEquals(listOf(true), kindle.readers.value?.map { it.removeFinished })
            catalog = open()
            assertEquals(
                "Paperwhite",
                catalog.devices.readers
                    .filterNotNull()
                    .first()
                    .single()
                    .name,
            )
        }

    @Test
    fun aDeviceThatLastSyncedWithAnOlderServerIsShown() =
        runBlocking<Unit> {
            signIn()
            devices = devices.without("firmware", "memory", "available", "used", "started")
            assertNull(catalog.devices.refresh())
            val reader = assertNotNull(catalog.devices.readers.value).single()
            assertEquals("82%", reader.facts.first { it.name == "Battery" }.value)
        }

    @Test
    fun anUnchangedLibraryIsNotReadAgain() =
        runBlocking<Unit> {
            signIn()
            books = "[]"
            assertNull(catalog.refresh())
            assertEquals(0, shown { it.isEmpty() }.size)
            assertNull(catalog.refresh())
            assertEquals(3, requests.count { it == "/api/v1/rpc/list_books" })
        }

    @Test
    fun aDownloadedBookStaysWhenTheServerNoLongerHasIt() =
        runBlocking<Unit> {
            signIn()
            downloadAlice()
            books = "[]"
            assertNull(catalog.refresh())
            assertEquals(listOf(1L), shown { it.size == 1 }.map { it.id })
            catalog.removeDownload(1)
            assertNull(shown { it.single().file == null }.single().file)
            assertEquals(emptyList(), files("books"))
        }

    @Test
    fun aFailedDownloadLeavesNothingBehind() =
        runBlocking<Unit> {
            signIn()
            assertNull(catalog.download(shown { it.size == 8 }.first { it.id == 2L }))
            assertEquals(Problem.Failed, catalog.problem.value)
            assertEquals(emptyMap(), catalog.downloads.value)
            assertEquals(emptyList(), files("books"))
        }

    @Test
    fun coversAreKeptUntilTheBookChanges() =
        runBlocking<Unit> {
            signIn()
            val alice = shown { it.size == 8 }.first { it.id == 1L }
            val cover = assertNotNull(catalog.cover(alice, 400))
            assertContentEquals(byteArrayOf(1, 2, 3), File(cover).readBytes())
            online = false
            assertEquals(cover, catalog.cover(alice, 400))
            assertNull(catalog.cover(alice, 800))
            online = true
            books = books.replace("\"lastModified\": \"2026-12-24", "\"lastModified\": \"2026-12-25")
            catalog.refresh()
            assertEquals(emptyList(), files("covers"))
        }

    @Test
    fun anEndedSessionKeepsTheLibraryAndAsksToSignInAgain() =
        runBlocking<Unit> {
            signIn()
            downloadAlice()
            token = "b".repeat(64)
            assertEquals(Problem.SignedOut, catalog.refresh())
            assertFalse(assertNotNull(catalog.account.value).signedIn)
            assertEquals(8, shown().size)
            assertNull(signIn())
            assertNotNull(shown().first { it.id == 1L }.file)
        }

    @Test
    fun anotherPersonStartsWithoutTheOldBooks() =
        runBlocking<Unit> {
            signIn()
            downloadAlice()
            session = session.replace("\"id\": 1", "\"id\": 2").replace("\"name\": \"admin\"", "\"name\": \"mia\"")
            assertNull(signIn())
            assertEquals(8, shown { all -> all.size == 8 && all.none { it.file != null } }.size)
            assertEquals(emptyList(), files("books"))
        }

    @Test
    fun signingOutRemovesEverything() =
        runBlocking<Unit> {
            signIn()
            downloadAlice()
            catalog.cover(shown().first { it.id == 1L }, 400)
            catalog.signOut()
            assertNull(catalog.account.value)
            assertNull(vault.text)
            assertEquals(emptyList(), files("books") + files("covers"))
            assertTrue("/api/v1/logout" in requests)
            withTimeout(10_000) { catalog.shown.first { it == null } }
            assertEquals(emptyList(), saved.entries().executeAsList())
            assertEquals(emptyList(), catalog.words.value)
        }
}
