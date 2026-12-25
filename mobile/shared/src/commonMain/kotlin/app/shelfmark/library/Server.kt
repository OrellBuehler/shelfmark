package app.shelfmark.library

import io.ktor.client.HttpClient
import io.ktor.client.HttpClientConfig
import io.ktor.client.plugins.HttpTimeout
import io.ktor.client.plugins.UserAgent
import io.ktor.client.plugins.timeout
import io.ktor.client.request.HttpRequestBuilder
import io.ktor.client.request.header
import io.ktor.client.request.prepareRequest
import io.ktor.client.request.setBody
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsChannel
import io.ktor.client.statement.bodyAsText
import io.ktor.client.statement.request
import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpMethod
import io.ktor.http.HttpStatusCode
import io.ktor.http.content.OutgoingContent
import io.ktor.http.contentLength
import io.ktor.http.contentType
import io.ktor.http.encodeURLParameter
import io.ktor.http.isSuccess
import io.ktor.http.setCookie
import io.ktor.utils.io.ByteWriteChannel
import io.ktor.utils.io.exhausted
import io.ktor.utils.io.readBuffer
import io.ktor.utils.io.writeFully
import kotlinx.coroutines.CancellationException
import kotlinx.io.buffered
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

internal const val COOKIE = "shelfmark_session"
private const val CHUNK = 64L * 1024
private const val PATIENCE = 180_000L

enum class Problem {
    Unreachable,
    NotShelfmark,
    Proxy,
    NotSetUp,
    WrongLogin,
    TooManyTries,
    SignedOut,
    Failed,
}

internal class Refused(
    val problem: Problem,
    reason: String? = null,
) : Exception(reason) {
    val text get() =
        message ?: when (problem) {
            Problem.Unreachable -> "The server can't be reached. Check your connection and try again."
            Problem.SignedOut -> "Your sign-in has ended."
            else -> "The server reported an error."
        }
}

@Serializable
internal data class Session(
    val auth: String,
    val setup: Boolean = false,
    val user: User? = null,
)

@Serializable
internal data class User(
    val id: Long,
    val name: String,
    val role: String? = null,
)

internal class Books(
    val tag: String?,
    val answers: List<JsonElement>,
)

internal val json = Json { ignoreUnknownKeys = true }

internal fun HttpClientConfig<*>.shelfmark(agent: String) {
    install(UserAgent) { this.agent = agent }
    install(HttpTimeout) {
        connectTimeoutMillis = 10_000
        socketTimeoutMillis = 30_000
    }
}

internal class Server(
    private val http: HttpClient,
    private val address: String,
    private val token: String? = null,
) {
    suspend fun session(): Pair<String, Session> =
        send(HttpMethod.Get, SESSION, { timeout { requestTimeoutMillis = 15_000 } }) { response ->
            val session = runCatching { json.decodeFromString<Session>(response.bodyAsText()) }.getOrNull()
            if (session == null) throw Refused(Problem.NotShelfmark)
            response.request.url
                .toString()
                .removeSuffix(SESSION) to session
        }

    suspend fun login(
        name: String,
        password: String,
    ): String {
        val login = JsonObject(mapOf("name" to JsonPrimitive(name), "password" to JsonPrimitive(password)))
        return send(HttpMethod.Post, "/api/login", { json(login) }) { response ->
            when {
                response.status == HttpStatusCode.Unauthorized -> throw Refused(Problem.WrongLogin)
                response.status == HttpStatusCode.TooManyRequests -> throw Refused(Problem.TooManyTries)
                !response.status.isSuccess() -> throw Refused(Problem.Failed)
            }
            response.setCookie().firstOrNull { it.name == COOKIE }?.value ?: throw Refused(Problem.Failed)
        }
    }

    suspend fun logout() = send(HttpMethod.Post, "/api/logout") {}

    suspend fun books(known: String?): Books? =
        call("list_books", mapOf("query" to JsonObject(mapOf("scope" to JsonPrimitive("all")))), known) { response ->
            if (response.status == HttpStatusCode.NotModified) {
                null
            } else {
                Books(response.headers[HttpHeaders.ETag], json.parseToJsonElement(response.bodyAsText()).jsonArray)
            }
        }

    suspend fun searches(): List<Search> = call("saved_searches", emptyMap()) { json.decodeFromString(it.bodyAsText()) }

    suspend fun find(query: String): Set<Long> {
        val search = mapOf("scope" to JsonPrimitive("all"), "search" to JsonPrimitive(query))
        return call("list_books", mapOf("query" to JsonObject(search))) { response ->
            json.decodeFromString<List<Entry>>(response.bodyAsText()).mapTo(mutableSetOf()) { it.id }
        }
    }

    suspend fun sync(sent: Sent): News = call("sync", json.encodeToJsonElement(sent).jsonObject) { json.decodeFromString(it.bodyAsText()) }

    suspend fun stats(offset: Int): Pair<String, Stats> =
        call("reading_stats", mapOf("offset" to JsonPrimitive(offset))) { response ->
            response.bodyAsText().let { it to json.decodeFromString(it) }
        }

    suspend fun setGoals(goals: Map<String, Long>) = call("set_reading_goals", mapOf("goals" to json.encodeToJsonElement(goals))) {}

    suspend fun countries(): List<Country> = call("discover_countries", emptyMap()) { json.decodeFromString(it.bodyAsText()) }

    suspend fun ideas(country: String): List<Idea> = call("discover_shelves", ebooks(country)) { json.decodeFromString(it.bodyAsText()) }

    suspend fun tips(
        shelf: String,
        country: String,
    ): List<Tip> =
        call("discover_shelf", ebooks(country) + ("id" to JsonPrimitive(shelf)), patient = true) {
            json.decodeFromString(it.bodyAsText())
        }

    suspend fun search(
        text: String,
        country: String,
    ): List<Tip> =
        call("discover_search", ebooks(country) + ("text" to JsonPrimitive(text)), patient = true) {
            json.decodeFromString(it.bodyAsText())
        }

    suspend fun wishes(country: String): String = call("wishlist", mapOf("country" to JsonPrimitive(country))) { it.bodyAsText() }

    suspend fun setWish(
        tip: Tip,
        wish: Wish?,
    ) = call("wishlist_set", mapOf("item" to json.encodeToJsonElement(tip), "mark" to JsonPrimitive(wish?.sent))) {}

    suspend fun text(key: String): String =
        call("discover_description", mapOf("key" to JsonPrimitive(key)), patient = true) { response ->
            json
                .parseToJsonElement(response.bodyAsText())
                .jsonPrimitive.contentOrNull
                .orEmpty()
        }

    suspend fun add(book: Long): Long =
        call("discover_add", mapOf("gutenbergId" to JsonPrimitive(book)), patient = true) { json.decodeFromString(it.bodyAsText()) }

    suspend fun fleet(): String = call("kindle_status", emptyMap()) { it.bodyAsText() }

    suspend fun send(parcel: Parcel) =
        call("kindle_send", mapOf("target" to JsonPrimitive(parcel.target), "ids" to JsonArray(listOf(JsonPrimitive(parcel.bookId))))) {}

    suspend fun unsend(parcel: Parcel) = call("kindle_remove", parcel.address()) {}

    suspend fun takeOff(parcel: Parcel) = call("kindle_remove_from_device", parcel.address()) {}

    private fun Parcel.address() = mapOf("target" to JsonPrimitive(target), "bookId" to JsonPrimitive(bookId))

    suspend fun setAuto(
        target: String,
        on: Boolean,
    ) = call("kindle_set_auto", mapOf("target" to JsonPrimitive(target), "auto" to JsonPrimitive(on))) {}

    suspend fun setRemoveFinished(
        target: String,
        on: Boolean,
    ) = call("kindle_set_remove_finished", mapOf("target" to JsonPrimitive(target), "on" to JsonPrimitive(on))) {}

    suspend fun files(target: String): Listing =
        call("kindle_device_files", mapOf("target" to JsonPrimitive(target))) { json.decodeFromString(it.bodyAsText()) }

    suspend fun removeFiles(
        target: String,
        paths: List<String>,
        remove: Boolean,
    ) = call(
        "kindle_remove_files",
        mapOf("target" to JsonPrimitive(target), "paths" to JsonArray(paths.map(::JsonPrimitive)), "remove" to JsonPrimitive(remove)),
    ) {}

    private fun ebooks(country: String) = mapOf("scope" to JsonPrimitive("ebooks"), "country" to JsonPrimitive(country))

    suspend fun about(id: Long): String =
        call("get_book", mapOf("id" to JsonPrimitive(id))) { response ->
            val book = json.parseToJsonElement(response.bodyAsText()).jsonObject
            book["comments"]?.jsonPrimitive?.contentOrNull.orEmpty()
        }

    suspend fun book(id: Long): Metadata = call("get_book", mapOf("id" to JsonPrimitive(id))) { json.decodeFromString(it.bodyAsText()) }

    suspend fun update(
        id: Long,
        patch: JsonObject,
    ) = call("update_book", mapOf("id" to JsonPrimitive(id), "patch" to patch)) {}

    suspend fun delete(id: Long) = call("delete_books", mapOf("ids" to JsonArray(listOf(JsonPrimitive(id))))) {}

    suspend fun identify(
        title: String,
        authors: List<String>,
        isbn: String,
    ): List<Match> {
        val query =
            JsonObject(
                mapOf(
                    "title" to JsonPrimitive(title.ifEmpty { null }),
                    "authors" to JsonArray(authors.map(::JsonPrimitive)),
                    "isbn" to JsonPrimitive(isbn.ifEmpty { null }),
                ),
            )
        return call("identify", mapOf("query" to query), patient = true) { json.decodeFromString(it.bodyAsText()) }
    }

    suspend fun fetchCover(
        id: Long,
        url: String,
    ) = call("set_cover_from_url", mapOf("id" to JsonPrimitive(id), "url" to JsonPrimitive(url)), patient = true) {}

    suspend fun setCover(
        id: Long,
        token: String,
    ) = call("set_cover_from_file", mapOf("id" to JsonPrimitive(id), "path" to JsonPrimitive(token))) {}

    suspend fun removeCover(id: Long) = call("remove_cover", mapOf("id" to JsonPrimitive(id))) {}

    suspend fun addFormat(
        id: Long,
        token: String,
    ) = call("add_format", mapOf("id" to JsonPrimitive(id), "path" to JsonPrimitive(token)), patient = true) {}

    suspend fun removeFormat(
        id: Long,
        format: String,
    ) = call("remove_format", mapOf("id" to JsonPrimitive(id), "format" to JsonPrimitive(format))) {}

    suspend fun addBook(token: String): Outcome =
        call("add_books", mapOf("paths" to JsonArray(listOf(JsonPrimitive(token)))), patient = true) {
            json.decodeFromString<List<Outcome>>(it.bodyAsText()).first()
        }

    suspend fun upload(
        file: Path,
        name: String,
        onProgress: (Float) -> Unit = {},
    ): String {
        val size = SystemFileSystem.metadataOrNull(file)?.size ?: throw Refused(Problem.Failed, "The file can't be read.")
        return send(HttpMethod.Post, "/api/uploads?name=${name.encodeURLParameter()}", {
            timeout { socketTimeoutMillis = PATIENCE }
            setBody(Sending(file, size, onProgress))
        }) { response ->
            check(response)
            json.decodeFromString<Map<String, String>>(response.bodyAsText()).getValue("token")
        }
    }

    private class Sending(
        private val file: Path,
        override val contentLength: Long,
        private val onProgress: (Float) -> Unit,
    ) : OutgoingContent.WriteChannelContent() {
        override val contentType = ContentType.Application.OctetStream

        override suspend fun writeTo(channel: ByteWriteChannel) {
            val chunk = ByteArray(CHUNK.toInt())
            var sent = 0L
            SystemFileSystem.source(file).buffered().use { source ->
                while (true) {
                    val read = source.readAtMostTo(chunk)
                    if (read < 0) break
                    channel.writeFully(chunk, 0, read)
                    sent += read
                    onProgress(sent.toFloat() / contentLength)
                }
            }
        }
    }

    suspend fun start(
        op: String,
        args: Map<String, JsonElement>,
    ): Long =
        rest(HttpMethod.Post, "/api/jobs/$op", JsonObject(args)) { response ->
            json.decodeFromString<Running>(response.bodyAsText()).id
        }

    suspend fun step(job: Long): Step? =
        send(HttpMethod.Get, "/api/jobs/$job") { response ->
            if (response.status == HttpStatusCode.NotFound) {
                Step.failed("The server was restarted, so this stopped early.")
            } else {
                check(response)
                json.decodeFromString<Running>(response.bodyAsText()).event
            }
        }

    suspend fun stop(job: Long) = call("job_cancel", mapOf("id" to JsonPrimitive(job))) {}

    @Serializable
    private data class Running(
        val id: Long = 0,
        val event: Step? = null,
    )

    suspend fun audible(
        op: String,
        vararg args: Pair<String, JsonElement>,
    ): AudibleStatus = call(op, mapOf(*args), patient = true) { json.decodeFromString(it.bodyAsText()) }

    suspend fun startSignIn(market: Market): SignIn =
        call("audible_login_start", mapOf("locale" to JsonPrimitive(market.key))) { json.decodeFromString(it.bodyAsText()) }

    suspend fun finishSignIn(
        id: String,
        address: String,
    ) = audible("audible_login_finish", "id" to JsonPrimitive(id), "redirect" to JsonPrimitive(address))

    suspend fun cancelSignIn(id: String) = call("audible_login_cancel", mapOf("id" to JsonPrimitive(id))) {}

    suspend fun audibleFolders(): AudibleFolders = call("audible_download_target", emptyMap()) { json.decodeFromString(it.bodyAsText()) }

    suspend fun setAudibleFolder(root: Long): AudibleFolders =
        call("audible_set_download_target", mapOf("rootId" to JsonPrimitive(root))) { json.decodeFromString(it.bodyAsText()) }

    suspend fun audioStatus(): AudioStatus = call("audio_status", emptyMap()) { json.decodeFromString(it.bodyAsText()) }

    suspend fun directory(path: String?): Directory =
        call("browse_dirs", mapOf("path" to JsonPrimitive(path))) { json.decodeFromString(it.bodyAsText()) }

    suspend fun addAudioFolder(path: String?): AudioFolder =
        call("audio_add_root", mapOf("path" to JsonPrimitive(path), "inLibrary" to JsonPrimitive(path == null))) {
            json.decodeFromString(it.bodyAsText())
        }

    suspend fun setAudioFolder(
        id: Long,
        setting: String,
        on: Boolean,
    ) = call("audio_update_root", mapOf("id" to JsonPrimitive(id), "patch" to JsonObject(mapOf(setting to JsonPrimitive(on))))) {}

    suspend fun locateAudioFolder(
        id: Long,
        path: String,
    ) = call("audio_locate_root", mapOf("id" to JsonPrimitive(id), "path" to JsonPrimitive(path))) {}

    suspend fun removeAudioFolder(id: Long) = call("audio_remove_root", mapOf("id" to JsonPrimitive(id))) {}

    suspend fun forgetMissing(id: Long) = call("audio_forget_missing", mapOf("id" to JsonPrimitive(id))) {}

    suspend fun logins(): List<Login> = rest(HttpMethod.Get, "/api/account/sessions") { json.decodeFromString(it.bodyAsText()) }

    suspend fun removeLogin(id: String) = rest(HttpMethod.Delete, "/api/account/sessions/$id") {}

    suspend fun changePassword(
        current: String,
        password: String,
    ) = rest(
        HttpMethod.Post,
        "/api/account/password",
        JsonObject(mapOf("current" to JsonPrimitive(current), "password" to JsonPrimitive(password))),
    ) {}

    suspend fun members(): List<Member> = rest(HttpMethod.Get, "/api/users") { json.decodeFromString(it.bodyAsText()) }

    suspend fun addMember(
        name: String,
        password: String,
        role: String,
    ): Member {
        val member = mapOf("name" to JsonPrimitive(name), "password" to JsonPrimitive(password), "role" to JsonPrimitive(role))
        return rest(HttpMethod.Post, "/api/users", JsonObject(member)) { json.decodeFromString(it.bodyAsText()) }
    }

    suspend fun changeMember(
        id: Long,
        patch: Pair<String, JsonElement>,
    ): Member = rest(HttpMethod.Patch, "/api/users/$id", JsonObject(mapOf(patch))) { json.decodeFromString(it.bodyAsText()) }

    suspend fun deleteMember(id: Long) = rest(HttpMethod.Delete, "/api/users/$id") {}

    private suspend fun <T> rest(
        method: HttpMethod,
        path: String,
        body: JsonElement? = null,
        read: suspend (HttpResponse) -> T,
    ): T =
        send(method, path, { if (body != null) json(body) }) { response ->
            check(response)
            read(response)
        }

    suspend fun audiobook(id: Long): String = call("audiobook", mapOf("id" to JsonPrimitive(id))) { it.bodyAsText() }

    @OptIn(ExperimentalUuidApi::class)
    suspend fun save(
        path: String,
        target: Path,
        size: Long? = null,
        onProgress: (Float) -> Unit = {},
    ) {
        val part = Path(if (size == null) "$target.${Uuid.random()}.part" else "$target.part")
        val before = size?.let { SystemFileSystem.metadataOrNull(part)?.size?.takeIf { it < size } } ?: 0
        try {
            val saved =
                send(HttpMethod.Get, path, { if (before > 0) header(HttpHeaders.Range, "bytes=$before-") }) { response ->
                    check(response)
                    write(response, part, if (response.status == HttpStatusCode.PartialContent) before else 0, size, onProgress)
                }
            if (size != null && saved != size) {
                SystemFileSystem.delete(part)
                throw Refused(Problem.Failed)
            }
            SystemFileSystem.atomicMove(part, target)
        } finally {
            if (size == null) SystemFileSystem.delete(part, mustExist = false)
        }
    }

    private suspend fun write(
        response: HttpResponse,
        part: Path,
        before: Long,
        size: Long?,
        onProgress: (Float) -> Unit,
    ): Long {
        val body = response.bodyAsChannel()
        val total = size ?: response.contentLength()
        var saved = before
        SystemFileSystem.sink(part, append = before > 0).buffered().use { sink ->
            while (!body.exhausted()) {
                saved += body.readBuffer(CHUNK).transferTo(sink)
                if (total != null) onProgress(saved.toFloat() / total)
            }
        }
        return saved
    }

    private suspend fun <T> call(
        op: String,
        args: Map<String, JsonElement>,
        known: String? = null,
        patient: Boolean = false,
        read: suspend (HttpResponse) -> T,
    ): T =
        send(HttpMethod.Post, "/api/rpc/$op", {
            json(JsonObject(args))
            if (patient) timeout { socketTimeoutMillis = PATIENCE }
            if (known != null) header(HttpHeaders.IfNoneMatch, known)
        }) { response ->
            check(response)
            read(response)
        }

    private suspend fun check(response: HttpResponse) =
        when {
            response.status == HttpStatusCode.Unauthorized -> throw Refused(Problem.SignedOut)
            response.status == HttpStatusCode.NotModified || response.status.isSuccess() -> {}
            else -> throw Refused(Problem.Failed, reason(response))
        }

    private suspend fun reason(response: HttpResponse) =
        runCatching {
            json
                .parseToJsonElement(response.bodyAsText())
                .jsonObject["error"]
                ?.jsonPrimitive
                ?.contentOrNull
        }.getOrNull() ?: "This is too large for your server.".takeIf { response.status == HttpStatusCode.PayloadTooLarge }

    private suspend fun <T> send(
        method: HttpMethod,
        path: String,
        prepare: HttpRequestBuilder.() -> Unit = {},
        read: suspend (HttpResponse) -> T,
    ): T =
        try {
            http
                .prepareRequest(address + path) {
                    this.method = method
                    header("X-Shelfmark", "1")
                    if (token != null) header(HttpHeaders.Cookie, "$COOKIE=$token")
                    prepare()
                }.execute(read)
        } catch (stopped: CancellationException) {
            throw stopped
        } catch (refused: Refused) {
            throw refused
        } catch (_: SerializationException) {
            throw Refused(Problem.Failed)
        } catch (_: Exception) {
            throw Refused(Problem.Unreachable)
        }

    private fun HttpRequestBuilder.json(body: JsonElement) {
        contentType(ContentType.Application.Json)
        setBody(body.toString())
    }

    private companion object {
        const val SESSION = "/api/session"
    }
}
