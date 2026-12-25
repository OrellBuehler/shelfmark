package app.shelfmark.library

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.engine.mock.toByteArray
import io.ktor.http.HttpStatusCode
import io.ktor.http.fullPath
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import java.io.File
import java.io.IOException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class SettingsTest {
    private val asked = mutableListOf<String>()
    private val answers = mutableMapOf<String, String>()
    private val steps = Channel<String?>(Channel.UNLIMITED)
    private var refreshed = 0

    private val server =
        Server(
            HttpClient(
                MockEngine { request ->
                    val op =
                        request.url.fullPath
                            .removePrefix("/api/")
                            .removePrefix("rpc/")
                    if (op == "jobs/7") {
                        val step = steps.receive() ?: throw IOException("offline")
                        val status = if (step.isEmpty()) HttpStatusCode.NotFound else HttpStatusCode.OK
                        return@MockEngine respond(if (step == "null" || "\"op\"" in step) step else """{"id":7,"event":$step}""", status)
                    }
                    asked += "${request.method.value} $op ${request.body.toByteArray().decodeToString()}".trim()
                    val answer = answers[op]
                    when {
                        op.startsWith("jobs/") -> respond("""{"id":7}""")
                        answer?.startsWith("{\"error\"") == true -> respond(answer, HttpStatusCode.BadRequest)
                        else -> respond(answer ?: "null")
                    }
                },
            ) { shelfmark("test") },
            "https://books.example.com",
            "token",
        )

    private val reach: suspend (suspend (Server) -> Unit) -> Refused? = { work ->
        try {
            work(server)
            null
        } catch (refused: Refused) {
            refused
        }
    }

    private val audible = Audible("ch", CoroutineScope(Dispatchers.Default), reach) { refreshed++ }
    private val folders = AudioFolders(CoroutineScope(Dispatchers.Default), reach) { refreshed++ }
    private val people = People { reach(it)?.text }

    private fun sample(name: String) = File("../sample/$name.json").readText()

    private suspend fun Errand.end() = outcome.first { it != null }.also { stage.first { it == null } }

    private fun title(id: Long) = Entry(-id, "Title $id", audiobookId = id, audio = Audio(state = REMOTE))

    @Test
    fun signsInToAudible() =
        runBlocking {
            answers["audible_status"] = sample("audible")
            answers["audible_download_target"] = sample("target")
            answers["audible_login_start"] =
                """{"id":"l1","url":"https://www.amazon.de/ap/signin?x=1","landing":"https://www.audible.de/ap/maplanding"}"""
            answers["audible_login_finish"] = sample("audible")
            steps.send("""{"event":"done","result":{"accounts":1,"titles":1200,"added":3,"removed":0,"failed":[]}}""")

            assertEquals(Market.Germany, audible.market)
            assertNull(audible.load())
            val status = assertNotNull(audible.status.value)
            assertTrue(status.isConnected)
            assertEquals("United States", status.accounts.single().facts)
            assertEquals(Market.UnitedStates, audible.market)
            assertEquals(
                "Audiobooks",
                audible.folders.value
                    ?.chosen
                    ?.label,
            )
            assertNull(audible.folders.value?.problem(isAdmin = false))

            assertEquals("The server gave an address that doesn't belong to Amazon.", audible.signIn(Market.UnitedKingdom))
            assertNull(audible.signInPage.value)
            assertNull(audible.signIn(Market.Germany))
            val signIn = assertNotNull(audible.signInPage.value)
            assertFalse(signIn.isDone("https://www.amazon.de/ap/signin?openid.return_to=https://www.audible.de/ap/maplanding"))
            assertFalse(signIn.isDone("https://www.audible.de.example.com/ap/maplanding?code=1"))
            val landed = "https://www.audible.de/ap/maplanding?openid.oa2.authorization_code=1"
            assertTrue(signIn.isDone(landed))
            asked.clear()
            assertNull(audible.finish(landed))
            assertEquals("1,200 titles, 3 new", audible.syncing.end())
            assertEquals("""POST audible_login_finish {"id":"l1","redirect":"$landed"}""", asked.first())
            assertEquals("POST jobs/audible_sync {}", asked[1])
            assertNull(audible.signInPage.value)
            assertEquals(1, refreshed)
        }

    @Test
    fun addsTitlesOneAfterTheOther() =
        runBlocking {
            steps.send("null")
            steps.send("""{"event":"progress","phase":"downloading","done":50,"total":100,"current":"Title 1","item":1,"items":2}""")
            audible.add(listOf(title(1), title(2)))
            val stage = audible.adding.stage.first { it?.part != null }
            assertEquals(Stage("Title 1", "1 of 2 · Downloading", 0.5f), stage)
            audible.add(listOf(title(2), title(3)))
            assertEquals(listOf(1L, 2L, 3L), audible.waiting.first { it.size == 3 })
            steps.send(null)
            steps.send(
                """{"event":"done","result":{"done":1,"failed":[{"audiobookId":2,"title":"Title 2","message":"No license."}],"cancelled":false}}""",
            )
            steps.send("""{"event":"cancelled"}""")
            assertEquals(listOf(3L), audible.waiting.first { it.size == 1 })
            assertEquals(mapOf(2L to "No license."), audible.failed.value)
            audible.waiting.first { it.isEmpty() }
            assertEquals("Cancelled", audible.adding.end())
            assertEquals(
                listOf("""POST jobs/audible_download {"ids":[1,2]}""", """POST jobs/audible_download {"ids":[3]}"""),
                asked.filter { "jobs/" in it },
            )
            assertEquals(2, refreshed)
        }

    @Test
    fun jobsCanBeStoppedAndGetLost() =
        runBlocking {
            steps.send("""{"event":"progress","phase":"library","done":1,"total":0,"current":"Ann"}""")
            audible.sync()
            assertEquals(
                Stage("Reading your Audible library", "1 title so far"),
                audible.syncing.stage.first {
                    it?.detail?.isNotEmpty() ==
                        true
                },
            )
            audible.syncing.stop()
            steps.send("""{"event":"cancelled"}""")
            assertEquals("Cancelled", audible.syncing.end())
            assertTrue("""POST job_cancel {"id":7}""" in asked)

            steps.send("")
            audible.sync()
            assertEquals(
                "The server was restarted, so this stopped early.",
                audible.syncing.outcome.first { it != null && it != "Cancelled" },
            )
        }

    @Test
    fun audiobookFoldersAreAddedAndScanned() =
        runBlocking {
            answers["audio_status"] = sample("audio")
            answers["browse_dirs"] = sample("directory")
            answers["audio_add_root"] = """{"id":4,"path":"/srv/media/More","inLibrary":false,"managed":false,"enabled":true}"""
            steps.send(json.parseToJsonElement(sample("scan")).toString())
            assertNull(folders.load())
            val folder = assertNotNull(folders.all.value).single()
            assertEquals("Audiobooks" to "2 audiobooks", folder.name to folder.facts)
            assertEquals(1_798_135_200_000, folder.scanned)
            assertTrue(folder.managed && folder.available && !folder.scanFailed)

            assertNull(folders.browse(null))
            val directory = assertNotNull(folders.directory.value)
            assertEquals("/srv/media" to listOf("Audiobooks"), directory.path to directory.dirs.map { it.name })
            asked.clear()
            assertNull(folders.add("/srv/media/More"))
            assertEquals("2 audiobooks, 1 new", folders.scanning.end())
            assertEquals("""POST audio_add_root {"path":"/srv/media/More","inLibrary":false}""", asked.first())
            assertTrue("""POST jobs/audio_scan {"rootIds":[4]}""" in asked)

            answers["audio_update_root"] = """{"error":"The folder is read-only"}"""
            assertEquals("The folder is read-only", folders.setManaged(folder, false))
            assertTrue("""POST audio_update_root {"id":1,"patch":{"managed":false}}""" in asked)
        }

    @Test
    fun anAdminManagesPeople() =
        runBlocking {
            answers["users"] = sample("users")
            answers["users/2"] = """{"id":2,"name":"mia","role":"admin","disabled":false,"created":1,"hasPassword":true}"""
            assertNull(people.loadMembers())
            val mia = assertNotNull(people.members.value).last()
            assertEquals("mia" to "Member · Disabled", mia.name to mia.facts)
            assertNull(people.setAdmin(mia, true))
            assertEquals("""PATCH users/2 {"role":"admin"}""", asked.last())
            assertEquals(listOf("Admin", "Admin"), people.members.value?.map { it.facts })
            assertNull(people.delete(mia))
            assertEquals("DELETE users/2", asked.last())
            assertEquals(1, people.members.value?.size)
        }

    @Test
    fun theAccountListsWhereItIsSignedIn() =
        runBlocking {
            answers["account/sessions"] =
                """[
                {"id":"a","created":1,"lastSeen":5,"agent":"Mozilla/5.0 (X11; Linux x86_64) Chrome/140 Safari/537","current":false},
                {"id":"b","created":1,"lastSeen":4,"agent":"Shelfmark 1.0","current":true}]"""
            assertNull(people.loadLogins())
            assertEquals(listOf("Shelfmark 1.0", "Chrome on Linux"), people.logins.value?.map { it.device })
            answers["account/sessions"] = sample("logins")
            assertNull(people.changePassword("correct horse", "a longer password"))
            assertEquals(
                "Unknown device",
                people.logins.value
                    ?.single()
                    ?.device,
            )
            assertEquals("The password needs at least 12 characters.", passwordProblem("short", "short"))
            assertEquals("The passwords are not the same.", passwordProblem("a longer password", "another password"))
            assertNull(passwordProblem("a longer password", "a longer password"))
        }
}
