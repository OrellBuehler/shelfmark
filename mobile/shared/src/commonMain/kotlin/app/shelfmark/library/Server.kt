package app.shelfmark.library

import app.shelfmark.api.apis.ShelfmarkApi
import app.shelfmark.api.models.AddBooksRequest
import app.shelfmark.api.models.AddFormatRequest
import app.shelfmark.api.models.AddOutcome
import app.shelfmark.api.models.AppLogin
import app.shelfmark.api.models.AppRequest
import app.shelfmark.api.models.AudibleLoginCancelRequest
import app.shelfmark.api.models.AudibleLoginFinishRequest
import app.shelfmark.api.models.AudibleLoginStartRequest
import app.shelfmark.api.models.AudibleRemoveAccountRequest
import app.shelfmark.api.models.AudibleSetDownloadTargetRequest
import app.shelfmark.api.models.AudioAddRootRequest
import app.shelfmark.api.models.AudioForgetMissingRequest
import app.shelfmark.api.models.AudioLocateRootRequest
import app.shelfmark.api.models.AudioRemoveRootRequest
import app.shelfmark.api.models.AudioUpdateRootRequest
import app.shelfmark.api.models.AudiobookRequest
import app.shelfmark.api.models.BookPatch
import app.shelfmark.api.models.BrowseDirsRequest
import app.shelfmark.api.models.Credentials
import app.shelfmark.api.models.DeleteBooksRequest
import app.shelfmark.api.models.DiscoverAddRequest
import app.shelfmark.api.models.DiscoverDescriptionRequest
import app.shelfmark.api.models.DiscoverMark
import app.shelfmark.api.models.DiscoverSearchRequest
import app.shelfmark.api.models.DiscoverShelfRequest
import app.shelfmark.api.models.DiscoverShelvesRequest
import app.shelfmark.api.models.GetBookRequest
import app.shelfmark.api.models.IdentifyQuery
import app.shelfmark.api.models.IdentifyRequest
import app.shelfmark.api.models.JobCancelRequest
import app.shelfmark.api.models.KindleDeviceFilesRequest
import app.shelfmark.api.models.KindleRemoveFilesRequest
import app.shelfmark.api.models.KindleRemoveFromDeviceRequest
import app.shelfmark.api.models.KindleRemoveRequest
import app.shelfmark.api.models.KindleSendRequest
import app.shelfmark.api.models.KindleSetAutoRequest
import app.shelfmark.api.models.KindleSetRemoveFinishedRequest
import app.shelfmark.api.models.ListBooksRequest
import app.shelfmark.api.models.ListQuery
import app.shelfmark.api.models.NewUser
import app.shelfmark.api.models.PasswordChange
import app.shelfmark.api.models.ReadingStatsRequest
import app.shelfmark.api.models.Refusal
import app.shelfmark.api.models.RemoveCoverRequest
import app.shelfmark.api.models.RemoveFormatRequest
import app.shelfmark.api.models.RootUpdate
import app.shelfmark.api.models.SavedSearch
import app.shelfmark.api.models.Scope
import app.shelfmark.api.models.SearchInsideRequest
import app.shelfmark.api.models.Session
import app.shelfmark.api.models.SetCoverFromFileRequest
import app.shelfmark.api.models.SetCoverFromUrlRequest
import app.shelfmark.api.models.SetPrefsRequest
import app.shelfmark.api.models.SetReadingGoalsRequest
import app.shelfmark.api.models.StartAudibleDownloadRequest
import app.shelfmark.api.models.StartAudioScanRequest
import app.shelfmark.api.models.Sync
import app.shelfmark.api.models.Synced
import app.shelfmark.api.models.UpdateBookRequest
import app.shelfmark.api.models.Uploaded
import app.shelfmark.api.models.UserChange
import app.shelfmark.api.models.UserRole
import app.shelfmark.api.models.WishlistRequest
import app.shelfmark.api.models.WishlistSetRequest
import io.ktor.client.HttpClient
import io.ktor.client.HttpClientConfig
import io.ktor.client.call.NoTransformationFoundException
import io.ktor.client.call.body
import io.ktor.client.plugins.HttpTimeout
import io.ktor.client.plugins.UserAgent
import io.ktor.client.plugins.api.Send
import io.ktor.client.plugins.api.createClientPlugin
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.client.plugins.defaultRequest
import io.ktor.client.request.HttpRequestBuilder
import io.ktor.client.request.header
import io.ktor.client.request.prepareRequest
import io.ktor.client.request.setBody
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsChannel
import io.ktor.client.statement.request
import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpMethod
import io.ktor.http.HttpStatusCode
import io.ktor.http.content.OutgoingContent
import io.ktor.http.contentLength
import io.ktor.http.encodeURLParameter
import io.ktor.http.encodedPath
import io.ktor.http.isSuccess
import io.ktor.http.setCookie
import io.ktor.serialization.ContentConvertException
import io.ktor.serialization.ContentConverter
import io.ktor.serialization.kotlinx.KotlinxSerializationConverter
import io.ktor.util.reflect.TypeInfo
import io.ktor.utils.io.ByteReadChannel
import io.ktor.utils.io.ByteWriteChannel
import io.ktor.utils.io.charsets.Charset
import io.ktor.utils.io.exhausted
import io.ktor.utils.io.readBuffer
import io.ktor.utils.io.writeFully
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.io.buffered
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlin.time.Duration.Companion.seconds
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid
import app.shelfmark.api.infrastructure.HttpResponse as Answer

internal const val COOKIE = "shelfmark_session"
internal const val APPEARANCE = "appearance"
private const val VERSIONED = "/api/v1/"
private const val UNVERSIONED = "/api/"
private const val CHUNK = 64L * 1024
private const val PATIENCE = 180_000L
private const val PASSAGES = 100L
private val missing = listOf("Command search_inside not found", "This needs an admin account")

enum class Problem {
    Unreachable,
    NotShelfmark,
    Proxy,
    NotSetUp,
    WrongLogin,
    NeedsCode,
    WrongCode,
    TooManyTries,
    SignedOut,
    Outdated,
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
            Problem.Outdated -> "Your server is too old for this app. Update the server."
            else -> "The server reported an error."
        }
}

internal class Books(
    val tag: String?,
    val entries: List<Entry>,
)

internal val json = Json { ignoreUnknownKeys = true }

private val sending = KotlinxSerializationConverter(json)
private val reading = KotlinxSerializationConverter(Json(json) { explicitNulls = false })

private object Converter : ContentConverter by sending {
    override suspend fun deserialize(
        charset: Charset,
        typeInfo: TypeInfo,
        content: ByteReadChannel,
    ) = reading.deserialize(charset, typeInfo, content)
}

internal fun HttpClientConfig<*>.shelfmark(agent: String) {
    install(UserAgent) { this.agent = agent }
    install(HttpTimeout) {
        connectTimeoutMillis = 10_000
        socketTimeoutMillis = 30_000
    }
}

internal class Server(
    http: HttpClient,
    val address: String,
    val token: String? = null,
) {
    private var base: String? = null

    private val versions =
        createClientPlugin("Versions") {
            on(Send) { request ->
                val known = base
                val path = request.url.encodedPath
                request.url.encodedPath = path.replace(VERSIONED, known ?: VERSIONED)
                val call = proceed(request)
                val status = call.response.status
                if (known != null || VERSIONED !in path) return@on call
                if (status.isSuccess()) base = VERSIONED
                val old = status == HttpStatusCode.NotFound || status == HttpStatusCode.Unauthorized && path.endsWith("/session")
                if (!old) return@on call
                request.url.encodedPath = path.replace(VERSIONED, UNVERSIONED)
                proceed(request).also { if (it.response.status.isSuccess()) base = UNVERSIONED }
            }
        }

    private val quick =
        http.config {
            install(versions)
            install(ContentNegotiation) {
                register(ContentType.Application.Json, Converter)
                removeIgnoredType<String>()
            }
            defaultRequest {
                header("X-Shelfmark", "1")
                if (token != null) header(HttpHeaders.Cookie, "$COOKIE=$token")
            }
        }
    private val patient = quick.config { install(HttpTimeout) { socketTimeoutMillis = PATIENCE } }
    private val api = ShelfmarkApi(address, quick)
    private val slow = ShelfmarkApi(address, patient)

    suspend fun session(): Pair<String, Session> =
        reach {
            val found = withTimeoutOrNull(15.seconds) { api.session() } ?: throw Refused(Problem.Unreachable)
            val session =
                try {
                    found.body()
                } catch (_: ContentConvertException) {
                    throw Refused(Problem.NotShelfmark)
                } catch (_: NoTransformationFoundException) {
                    throw Refused(Problem.NotShelfmark)
                }
            found.response.request.url
                .toString()
                .substringBeforeLast("/api/") to session
        }

    suspend fun login(
        name: String,
        password: String,
        code: String?,
    ): String =
        reach {
            if (base == null) session()
            val response = api.login(Credentials(name = name, password = password, code = code)).response
            when {
                response.status.isSuccess() -> {}
                response.status == HttpStatusCode.Unauthorized -> throw Refused(Problem.WrongLogin)
                response.status == HttpStatusCode.TooManyRequests -> throw Refused(Problem.TooManyTries)
                refusal(response)?.reason == "code" -> throw Refused(if (code == null) Problem.NeedsCode else Problem.WrongCode)
                else -> throw Refused(Problem.Failed)
            }
            cookie(response)
        }

    suspend fun startPasskey(): AppRequest =
        reach {
            if (base == null) session()
            val answer = api.startAppLogin()
            when (answer.response.status) {
                HttpStatusCode.Unauthorized, HttpStatusCode.NotFound -> throw Refused(Problem.Outdated)
                else -> check(answer.response)
            }
            answer.body()
        }

    suspend fun finishPasskey(
        request: AppRequest,
        code: String,
    ): String =
        reach {
            if (base == null) session()
            val response = api.appLogin(AppLogin(id = request.id, secret = request.secret, code = code)).response
            check(response)
            cookie(response)
        }

    private fun cookie(response: HttpResponse) =
        response.setCookie().firstOrNull { it.name == COOKIE }?.value ?: throw Refused(Problem.Failed)

    suspend fun logout() = tell { api.logout() }

    suspend fun books(known: String?): Books? =
        reach {
            val found = api.listBooks(ListBooksRequest(ListQuery(scope = Scope.all)), ifNoneMatch = known)
            if (found.response.status == HttpStatusCode.NotModified) return@reach null
            check(found.response)
            Books(found.response.headers[HttpHeaders.ETag], found.body().map { it.entry() })
        }

    suspend fun searches(): List<SavedSearch> = ask { api.savedSearches() }

    suspend fun find(query: String): Set<Long> =
        ask { api.listBooks(ListBooksRequest(ListQuery(search = query, scope = Scope.all))) }.mapTo(mutableSetOf()) { it.id }

    suspend fun inside(search: String): Passages =
        try {
            ask { slow.searchInside(SearchInsideRequest(search, PASSAGES)) }.passages(search)
        } catch (refused: Refused) {
            throw if (refused.message in missing) Refused(Problem.Outdated) else refused
        }

    suspend fun sync(sent: Sync): Synced = ask { api.sync(sent) }

    suspend fun stats(offset: Int): Stats = ask { api.readingStats(ReadingStatsRequest(offset.toLong())) }.stats()

    suspend fun setGoals(goals: Map<String, Long>) = tell { api.setReadingGoals(SetReadingGoalsRequest(goals)) }

    suspend fun countries(): List<Country> = ask { api.discoverCountries() }.map { it.country() }

    suspend fun ideas(country: String): List<Idea> =
        ask { api.discoverShelves(discoverShelvesRequest = DiscoverShelvesRequest(Scope.ebooks, country)) }.map { it.idea() }

    suspend fun tips(
        shelf: String,
        country: String,
    ): List<Tip> = ask { slow.discoverShelf(DiscoverShelfRequest(shelf, Scope.ebooks, country)) }.map { it.tip() }

    suspend fun search(
        text: String,
        country: String,
    ): List<Tip> = ask { slow.discoverSearch(DiscoverSearchRequest(text, Scope.ebooks, country)) }.map { it.tip() }

    suspend fun wishes(country: String): List<Tip> = ask { api.wishlist(wishlistRequest = WishlistRequest(country)) }.map { it.tip() }

    suspend fun setWish(
        tip: Tip,
        wish: Wish?,
    ) = tell { api.wishlistSet(WishlistSetRequest(tip.item(), DiscoverMark.decode(wish?.sent))) }

    suspend fun text(key: String): String = ask { slow.discoverDescription(DiscoverDescriptionRequest(key)) }

    suspend fun add(book: Long): Long = ask { slow.discoverAdd(DiscoverAddRequest(book)) }

    suspend fun fleet(): Fleet = ask { api.kindleStatus() }.fleet()

    suspend fun send(parcel: Parcel) = tell { api.kindleSend(KindleSendRequest(listOf(parcel.bookId), parcel.target)) }

    suspend fun unsend(parcel: Parcel) = tell { api.kindleRemove(KindleRemoveRequest(parcel.target, parcel.bookId)) }

    suspend fun takeOff(parcel: Parcel) = tell { api.kindleRemoveFromDevice(KindleRemoveFromDeviceRequest(parcel.target, parcel.bookId)) }

    suspend fun setAuto(
        target: String,
        on: Boolean,
    ) = tell { api.kindleSetAuto(KindleSetAutoRequest(target, on)) }

    suspend fun setRemoveFinished(
        target: String,
        on: Boolean,
    ) = tell { api.kindleSetRemoveFinished(KindleSetRemoveFinishedRequest(target, on)) }

    suspend fun files(target: String): Folder =
        ask { api.kindleDeviceFiles(KindleDeviceFilesRequest(target)) }.let { Folder(target, it.more, all = it.found()) }

    suspend fun removeFiles(
        target: String,
        paths: List<String>,
        remove: Boolean,
    ) = tell { api.kindleRemoveFiles(KindleRemoveFilesRequest(target, paths, remove)) }

    suspend fun about(id: Long): String = ask { api.getBook(GetBookRequest(id)) }.comments.orEmpty()

    suspend fun book(id: Long): Draft = ask { api.getBook(GetBookRequest(id)) }.draft()

    suspend fun update(
        id: Long,
        patch: BookPatch,
    ) = tell { api.updateBook(UpdateBookRequest(id, patch)) }

    suspend fun delete(id: Long) = tell { api.deleteBooks(DeleteBooksRequest(listOf(id))) }

    suspend fun identify(
        title: String,
        authors: List<String>,
        isbn: String,
    ): List<Match> {
        val query = IdentifyQuery(title.ifEmpty { null }, authors, isbn.ifEmpty { null })
        return ask { slow.identify(IdentifyRequest(query)) }.map { it.match() }
    }

    suspend fun fetchCover(
        id: Long,
        url: String,
    ) = tell { slow.setCoverFromUrl(SetCoverFromUrlRequest(id, url)) }

    suspend fun setCover(
        id: Long,
        token: String,
    ) = tell { api.setCoverFromFile(SetCoverFromFileRequest(id, token)) }

    suspend fun removeCover(id: Long) = tell { api.removeCover(RemoveCoverRequest(id)) }

    suspend fun addFormat(
        id: Long,
        token: String,
    ) = tell { slow.addFormat(AddFormatRequest(id, token)) }

    suspend fun removeFormat(
        id: Long,
        format: String,
    ) = tell { api.removeFormat(RemoveFormatRequest(id, format)) }

    suspend fun addBook(token: String): AddOutcome = ask { slow.addBooks(AddBooksRequest(listOf(token))) }.first()

    suspend fun scan(folders: List<Long>?): Long = ask { api.startAudioScan(StartAudioScanRequest(folders)) }.id

    suspend fun syncAudible(): Long = ask { api.startAudibleSync() }.id

    suspend fun downloadAudible(titles: List<Long>): Long = ask { api.startAudibleDownload(StartAudibleDownloadRequest(titles)) }.id

    suspend fun step(job: Long): Step? =
        reach {
            val found = api.job(job)
            if (found.response.status == HttpStatusCode.NotFound) {
                return@reach Step.failed("The server was restarted, so this stopped early.")
            }
            check(found.response)
            found.body().event?.step()
        }

    suspend fun stop(job: Long) = tell { api.jobCancel(JobCancelRequest(job)) }

    suspend fun appearance(): JsonObject? = (ask { api.getPrefs() } as? JsonObject)?.get(APPEARANCE) as? JsonObject

    suspend fun setAppearance(value: JsonObject) = tell { api.setPrefs(SetPrefsRequest(APPEARANCE, value)) }

    suspend fun audible(): AudibleStatus = ask { slow.audibleStatus() }.status()

    suspend fun startSignIn(market: Market): SignIn = ask { api.audibleLoginStart(AudibleLoginStartRequest(market.key)) }.page()

    suspend fun finishSignIn(
        id: String,
        address: String,
    ): AudibleStatus = ask { slow.audibleLoginFinish(AudibleLoginFinishRequest(id, address)) }.status()

    suspend fun cancelSignIn(id: String) = tell { api.audibleLoginCancel(AudibleLoginCancelRequest(id)) }

    suspend fun removeAudible(key: String): AudibleStatus = ask { slow.audibleRemoveAccount(AudibleRemoveAccountRequest(key)) }.status()

    suspend fun disconnectAudible(): AudibleStatus = ask { slow.audibleDisconnect() }.status()

    suspend fun audibleFolders(): AudibleFolders = ask { api.audibleDownloadTarget() }.folders()

    suspend fun setAudibleFolder(root: Long): AudibleFolders =
        ask { api.audibleSetDownloadTarget(AudibleSetDownloadTargetRequest(root)) }.folders()

    suspend fun audioFolders(): Pair<List<AudioFolder>, Int> {
        val status = ask { api.audioStatus() }
        return status.roots.map { it.folder() } to status.issues.distinctBy { it.set ?: "${it.rootId}|${it.path}" }.size
    }

    suspend fun directory(path: String?): Directory = ask { api.browseDirs(browseDirsRequest = BrowseDirsRequest(path)) }.directory()

    suspend fun addAudioFolder(path: String?): Long =
        ask { api.audioAddRoot(AudioAddRootRequest(inLibrary = path == null, path = path)) }.id

    suspend fun setAudioFolder(
        id: Long,
        patch: RootUpdate,
    ) = tell { api.audioUpdateRoot(AudioUpdateRootRequest(id, patch)) }

    suspend fun locateAudioFolder(
        id: Long,
        path: String,
    ) = tell { api.audioLocateRoot(AudioLocateRootRequest(id, path)) }

    suspend fun removeAudioFolder(id: Long) = tell { api.audioRemoveRoot(AudioRemoveRootRequest(id)) }

    suspend fun forgetMissing(id: Long) = tell { api.audioForgetMissing(AudioForgetMissingRequest(id)) }

    suspend fun logins(): List<Login> = ask { api.sessions() }.map { it.login() }

    suspend fun removeLogin(id: String) = tell { api.endSession(id) }

    suspend fun changePassword(
        current: String,
        password: String,
    ) = tell { api.changePassword(PasswordChange(current, password)) }

    suspend fun members(): List<Member> = ask { api.users() }.map { it.member() }

    suspend fun addMember(
        name: String,
        password: String,
        role: UserRole,
    ): Member = ask { api.createUser(NewUser(name, role, password)) }.member()

    suspend fun changeMember(
        id: Long,
        change: UserChange,
    ): Member = ask { api.updateUser(id, change) }.member()

    suspend fun deleteMember(id: Long) = tell { api.deleteUser(id) }

    suspend fun audiobook(id: Long): Audiobook = ask { api.audiobook(AudiobookRequest(id)) }.audiobook()

    suspend fun upload(
        file: Path,
        name: String,
        onProgress: (Float) -> Unit = {},
    ): String {
        val size = SystemFileSystem.metadataOrNull(file)?.size ?: throw Refused(Problem.Failed, "The file can't be read.")
        return stream(patient, HttpMethod.Post, "/api/v1/uploads?name=${name.encodeURLParameter()}", {
            setBody(Sending(file, size, onProgress))
        }) { it.body<Uploaded>().token }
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
                stream(quick, HttpMethod.Get, path, { if (before > 0) header(HttpHeaders.Range, "bytes=$before-") }) { response ->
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

    private suspend fun <T> stream(
        http: HttpClient,
        method: HttpMethod,
        path: String,
        prepare: HttpRequestBuilder.() -> Unit,
        read: suspend (HttpResponse) -> T,
    ): T =
        reach {
            http
                .prepareRequest(address + path) {
                    this.method = method
                    prepare()
                }.execute { response ->
                    check(response)
                    read(response)
                }
        }

    private suspend fun <T : Any> ask(call: suspend () -> Answer<T>): T =
        reach {
            val answer = call()
            check(answer.response)
            answer.body()
        }

    private suspend fun tell(call: suspend () -> Answer<*>) = reach { check(call().response) }

    private suspend fun check(response: HttpResponse) =
        when {
            response.status == HttpStatusCode.Unauthorized -> throw Refused(Problem.SignedOut)
            response.status.isSuccess() -> {}
            else -> throw Refused(Problem.Failed, reason(response))
        }

    private suspend fun refusal(response: HttpResponse) = runCatching { response.body<Refusal>() }.getOrNull()

    private suspend fun reason(response: HttpResponse) =
        refusal(response)?.error
            ?: "This is too large for your server.".takeIf { response.status == HttpStatusCode.PayloadTooLarge }

    private suspend fun <T> reach(work: suspend () -> T): T =
        try {
            work()
        } catch (stopped: CancellationException) {
            throw stopped
        } catch (refused: Refused) {
            throw refused
        } catch (_: ContentConvertException) {
            throw Refused(Problem.Outdated)
        } catch (_: NoTransformationFoundException) {
            throw Refused(Problem.Failed)
        } catch (_: Exception) {
            throw Refused(Problem.Unreachable)
        }
}
