package app.shelfmark.library

import app.cash.sqldelight.db.SqlDriver
import app.shelfmark.library.db.Database
import io.ktor.client.HttpClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.decodeFromJsonElement
import kotlin.time.Clock
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

interface Vault {
    fun load(): String?

    fun save(text: String?)
}

@Serializable
data class Account(
    val address: String,
    val user: Long,
    val name: String,
    internal val token: String? = null,
    val isAdmin: Boolean = false,
) {
    val signedIn get() = token != null
}

class Catalog internal constructor(
    driver: SqlDriver,
    private val http: HttpClient,
    private val vault: Vault,
    private val books: String,
    private val covers: String,
    private val phone: String,
    private val country: String = "us",
    private val offset: () -> Int = { 0 },
    private val now: () -> Long = { Clock.System.now().toEpochMilliseconds() },
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val table = Database(driver).libraryQueries
    private val journal = Journal(table) { id -> find(id)?.format?.takeIf { it != EPUB } }
    private val vocabulary = Vocabulary(table)
    private val changing = Mutex()
    private val syncing = Mutex()
    private val writing = Dispatchers.IO.limitedParallelism(1)
    private var later: Job? = null
    private val jobs = mutableMapOf<Long, Job>()
    private val entries = MutableStateFlow<List<Entry>?>(null)
    private val current = MutableStateFlow(vault.load()?.let { runCatching { json.decodeFromString<Account>(it) }.getOrNull() })
    private val filtering = MutableStateFlow(Filter())
    private val trouble = MutableStateFlow<Problem?>(null)
    private val running = MutableStateFlow(emptyMap<Long, Float>())
    private val searches = MutableStateFlow(emptyList<Search>())
    private val figures = MutableStateFlow<Stats?>(null)
    private val skipped = MutableStateFlow(emptyMap<Long, Set<String>>())
    private val index = entries.map { it?.let(::Index) }.stateIn(scope, SharingStarted.Eagerly, null)

    val account: StateFlow<Account?> = current.asStateFlow()
    val filter: StateFlow<Filter> = filtering.asStateFlow()
    val problem: StateFlow<Problem?> = trouble.asStateFlow()
    val spots: StateFlow<Map<Long, Spot>> = journal.spots
    val marks: StateFlow<Map<Long, List<Marking>>> = journal.marks
    val words: StateFlow<List<Vocable>> = vocabulary.words
    val stats: StateFlow<Stats?> = figures.asStateFlow()
    val downloads: StateFlow<Map<Long, Float>> = running.asStateFlow()
    val shown: StateFlow<List<Entry>?> =
        combine(index, filtering, searches) { index, filter, searches -> index?.find(filter, searches) }
            .stateIn(scope, SharingStarted.Eagerly, null)
    val choices: StateFlow<List<Choice>> =
        combine(index, searches) { index, searches -> index?.choices.orEmpty() + searches.map { Choice(Pick(Kind.Saved, it.name)) } }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())

    val discover = Discover(::reach, ::keep) { refresh() }
    val devices = Devices(::reach) { keep(DEVICES, it) }

    init {
        scope.launch(Dispatchers.IO) {
            listOf(books, covers).forEach { SystemFileSystem.createDirectories(Path(it)) }
            table.setting(ORDER).executeAsOneOrNull()?.let { order ->
                filtering.update { filter -> filter.copy(order = Order.entries.firstOrNull { it.name == order } ?: filter.order) }
            }
            changing.withLock {
                table.setting(SEARCHES).executeAsOneOrNull()?.let { searches.value = json.decodeFromString(it) }
                figures.value =
                    table.setting(STATS).executeAsOneOrNull()?.let { runCatching { json.decodeFromString<Stats>(it) }.getOrNull() }
                discover.load(
                    table.setting(Discover.COUNTRY).executeAsOneOrNull() ?: country,
                    table.setting(Discover.WISHES).executeAsOneOrNull(),
                )
                table.setting(SKIPPED).executeAsOneOrNull()?.let { skipped.value = json.decodeFromString(it) }
                devices.load(table.setting(DEVICES).executeAsOneOrNull())
                journal.load()
                vocabulary.load()
                load()
            }
        }
    }

    fun show(filter: Filter) {
        val before = filtering.value
        filtering.value = filter
        if (before.order != filter.order) scope.launch(Dispatchers.IO) { table.setSetting(ORDER, filter.order.name) }
    }

    fun browse(pick: Pick?) {
        show(Filter(order = filtering.value.order, pick = pick))
        if (pick?.kind == Kind.Saved) scope.launch { attempt { find(pick.name, signedIn()) } }
    }

    fun find(
        kind: Kind,
        search: String,
    ): List<Choice> {
        val words = search.words()
        return choices.value.filter { choice ->
            choice.pick.kind == kind &&
                choice.pick.name
                    .folded()
                    .let { name -> words.all { it in name } }
        }
    }

    fun find(id: Long): Entry? = entries.value?.find { it.id == id }

    fun entry(id: Long): Flow<Entry?> = entries.map { all -> all?.find { it.id == id } }.distinctUntilChanged()

    suspend fun signIn(
        address: String,
        name: String,
        password: String,
    ): Problem? =
        withContext(NonCancellable) {
            attempt {
                val (found, session) = Server(http, address.toAddress()).session()
                when {
                    session.auth != "accounts" -> throw Refused(Problem.Proxy)
                    session.setup -> throw Refused(Problem.NotSetUp)
                }
                val token = Server(http, found).login(name.trim(), password)
                val user = Server(http, found, token).session().second.user ?: throw Refused(Problem.Failed)
                val next = Account(found, user.id, user.name, token, user.role == "admin")
                changing.withLock {
                    val before = current.value
                    if (before != null && (before.address != next.address || before.user != next.user)) wipe()
                    keep(next)
                }
                refresh(next)
            }.also {
                sync()
                devices.refresh()
            }
        }

    suspend fun signOut() {
        val before = current.value ?: return
        withContext(Dispatchers.IO + NonCancellable) {
            changing.withLock {
                wipe()
                keep(null)
            }
            runCatching { Server(http, before.address, before.token).logout() }
        }
    }

    suspend fun refresh(): Problem? =
        attempt { refresh(signedIn()) }.also {
            sync()
            devices.refresh()
        }

    fun reading(id: Long) =
        Reading(
            place = spots.value[id]?.place,
            pace = { journal.paces.value[id] ?: Pace() },
            now = now,
            onPlace = { place, at -> write { journal.save(id, place, at) } },
            onRead = { read ->
                write {
                    journal.save(id, read)
                    val entry = entries.value?.find { it.id == id }
                    if (entry != null &&
                        (entry.state == null || entry.state == Status.Want)
                    ) {
                        rate(entry, Status.Reading.sent, null, read.start)
                    }
                }
            },
            skipped = skipped.value[id].orEmpty(),
            onSkip = { chapters ->
                skipped.update { it + (id to chapters) }
                scope.launch(writing) { changing.withLock { keep(SKIPPED, json.encodeToString(skipped.value)) } }
            },
            onCount = { pages -> write { journal.measure(id, pages) } },
        )

    fun setStatus(
        entry: Entry,
        status: Status?,
    ) = write { rate(entry, status?.sent, null, now()) }

    fun rate(
        entry: Entry,
        rating: Int?,
    ) = write { rate(entry, entries.value?.find { it.id == entry.id }?.status, rating ?: 0, now()) }

    private fun rate(
        entry: Entry,
        status: String?,
        rating: Int?,
        at: Long,
    ) {
        journal.rate(entry, status, rating, at)
        entries.update { it?.let(journal::rated) }
    }

    val ink: Ink
        get() =
            marks.value.values
                .flatten()
                .filter { it.ink != null }
                .maxByOrNull { it.created }
                ?.ink ?: Ink.Yellow

    @OptIn(ExperimentalUuidApi::class)
    fun mark(
        book: Long,
        quote: Quote,
        ink: Ink?,
    ): String {
        val id = Uuid.random().toHexString()
        write { journal.add(id, book, quote, ink, now()) }
        return id
    }

    fun change(mark: Marking) = write { journal.change(mark, gone = false, now()) }

    fun remove(mark: Marking) = write { journal.change(mark, gone = true, now()) }

    fun lookedUp(
        book: Long,
        quote: Quote,
    ) = write { vocabulary.add(book, quote, now()) }

    fun answer(
        word: Vocable,
        known: Boolean,
    ) = write { vocabulary.answer(word, known, now()) }

    fun remove(word: Vocable) = write { vocabulary.remove(word, now()) }

    fun due(): List<Vocable> = words.value.due(now())

    suspend fun newer(
        id: Long,
        known: Spot?,
    ): Spot? {
        sync(id)
        return spots.value[id]?.takeIf { it.device != null && it.at != known?.at }
    }

    fun send() {
        scope.launch { sync() }
    }

    suspend fun sync() = sync(null)

    private suspend fun sync(opened: Long?) {
        withContext(writing) {}
        withContext(Dispatchers.IO) {
            syncing.withLock {
                try {
                    exchange(signedIn(), opened)
                } catch (_: Refused) {
                }
            }
        }
    }

    private fun write(change: () -> Unit) {
        scope.launch(writing) {
            changing.withLock { change() }
            later?.cancel()
            later =
                scope.launch {
                    delay(QUIET)
                    sync()
                }
        }
    }

    @OptIn(ExperimentalUuidApi::class)
    private suspend fun exchange(
        account: Account,
        opened: Long?,
    ) {
        do {
            if (entries.value == null) return
            val id = table.setting(DEVICE).executeAsOneOrNull() ?: Uuid.random().toHexString().also { table.setSetting(DEVICE, it) }
            val spans = journal.spans()
            val annotations = journal.annotations()
            val words = vocabulary.waiting()
            val sent =
                Sent(
                    device = Device(id, phone),
                    sentAt = now(),
                    cursor = table.setting(CURSOR).executeAsOneOrNull(),
                    positions = journal.positions(),
                    spans = spans,
                    statuses = journal.statuses(),
                    annotations = annotations,
                    words = words,
                    books = (spans.map { it.book } + listOfNotNull(opened)).distinct(),
                )
            val news = server(account).sync(sent)
            changing.withLock {
                if (current.value != account) return
                journal.keep(sent, news)
                vocabulary.keep(words, news.words)
                entries.update { it?.let(journal::rated) }
                table.setSetting(CURSOR, news.cursor)
            }
        } while (news.more || spans.size == 500 || annotations.size == 200 || words.size == 200 && news.words != null)
    }

    suspend fun refreshStats(): Problem? {
        sync()
        return attempt { count(signedIn()) }
    }

    suspend fun setGoals(goals: List<Goal>): Problem? =
        attempt {
            val account = signedIn()
            server(account).setGoals(goals.associate { it.kind.sent to it.amount })
            count(account)
        }

    private suspend fun count(account: Account) {
        val (answer, found) = server(account).stats(offset())
        changing.withLock {
            if (current.value != account) return
            table.setSetting(STATS, answer)
            figures.value = found
        }
    }

    fun about(id: Long): Flow<String> =
        flow {
            table.about(id).executeAsOneOrNull()?.let { emit(it) }
            val account = current.value?.takeIf { it.signedIn } ?: return@flow
            val text = runCatching { server(account).about(id).withoutTags() }.getOrNull() ?: return@flow
            table.setAbout(id, text)
            emit(text)
        }.distinctUntilChanged().flowOn(Dispatchers.IO)

    suspend fun cover(
        entry: Entry,
        width: Int,
    ): String? =
        withContext(Dispatchers.IO) {
            val file = Path(covers, entry.coverName(width))
            if (!SystemFileSystem.exists(file)) {
                val account = current.value?.takeIf { it.signedIn && entry.hasCover } ?: return@withContext null
                try {
                    server(account).save("/api/covers/${entry.id}?w=$width", file)
                } catch (_: Refused) {
                    return@withContext null
                }
            }
            file.toString()
        }

    suspend fun download(entry: Entry): String? {
        start(entry)?.join()
        return entries.value?.find { it.id == entry.id }?.file
    }

    fun cancelDownload(id: Long) {
        jobs[id]?.cancel()
    }

    suspend fun removeDownload(id: Long) =
        withContext(Dispatchers.IO) {
            changing.withLock {
                val file = find(id)?.file
                table.removeDownload(id)
                if (file != null) SystemFileSystem.delete(Path(file), mustExist = false)
                load()
            }
        }

    private fun start(entry: Entry): Job? {
        if (entry.id in running.value) return jobs[entry.id]
        running.update { it + (entry.id to 0f) }
        val job =
            scope.launch(Dispatchers.IO) {
                try {
                    attempt { save(entry, signedIn()) }
                } finally {
                    running.update { it - entry.id }
                }
            }
        jobs[entry.id] = job
        return job
    }

    private suspend fun save(
        entry: Entry,
        account: Account,
    ) {
        val format = entry.format ?: return
        val name = "${entry.id}.${format.lowercase()}"
        var shown = 0f
        server(account).save("/api/books/${entry.id}/$format", Path(books, name)) { progress ->
            if (progress - shown >= STEP) {
                shown = progress
                running.update { it + (entry.id to progress) }
            }
        }
        changing.withLock {
            if (current.value?.user != account.user) return
            table.addDownload(entry.id, name)
            load()
        }
    }

    private suspend fun refresh(account: Account) {
        server(account).books(known()?.ifEmpty { null })?.let { keep(it, account) }
        val found = server(account).searches()
        changing.withLock {
            if (current.value != account) return
            keep(found.map { search -> searches.value.find { it.name == search.name && it.query == search.query } ?: search })
        }
        filtering.value.pick
            ?.takeIf { it.kind == Kind.Saved }
            ?.let { find(it.name, account) }
    }

    private suspend fun find(
        name: String,
        account: Account,
    ) {
        val wanted = searches.value.find { it.name == name } ?: return browse(null)
        val books = server(account).find(wanted.query)
        changing.withLock {
            if (current.value != account) return
            keep(searches.value.map { if (it.name == name && it.query == wanted.query) it.copy(books = books) else it })
        }
    }

    private fun keep(found: List<Search>) {
        table.setSetting(SEARCHES, json.encodeToString(found))
        searches.value = found
    }

    private suspend fun keep(
        answer: Books,
        account: Account,
    ) {
        val found = answer.answers.map { json.decodeFromJsonElement<Entry>(it).id to it.toString() }
        changing.withLock {
            if (current.value != account) return
            table.transaction {
                table.forgetEntries()
                found.forEach { (id, text) -> table.addEntry(id, text) }
                table.setSetting(TAG, answer.tag.orEmpty())
                table.removeSentStatuses()
            }
            load()
            tidyCovers()
        }
    }

    private suspend fun attempt(work: suspend () -> Unit): Problem? = run(work).also { trouble.value = it }

    private suspend fun reach(work: suspend (Server) -> Unit): Problem? = run { work(server(signedIn())) }

    private suspend fun run(work: suspend () -> Unit): Problem? =
        withContext(Dispatchers.IO) {
            val found =
                try {
                    work()
                    null
                } catch (refused: Refused) {
                    refused.problem
                }
            if (found == Problem.SignedOut) current.value?.let { keep(it.copy(token = null)) }
            found
        }

    private fun signedIn() = current.value?.takeIf { it.signedIn } ?: throw Refused(Problem.SignedOut)

    private fun server(account: Account) = Server(http, account.address, account.token)

    private fun keep(account: Account?) {
        vault.save(account?.let { json.encodeToString(it) })
        current.value = account
    }

    private fun keep(
        name: String,
        text: String,
    ) {
        if (current.value?.signedIn == true) table.setSetting(name, text)
    }

    private fun known() = table.setting(TAG).executeAsOneOrNull()

    private fun load() {
        if (known() == null) return
        entries.value =
            journal.rated(
                table.entries().executeAsList().map { (answer, file) ->
                    json.decodeFromString<Entry>(answer).copy(file = file?.let { Path(books, it).toString() })
                },
            )
    }

    private fun wipe() {
        jobs.values.forEach { it.cancel() }
        table.transaction {
            table.removeEntries()
            table.removeAbouts()
            table.removeDownloads()
            table.removeSettings()
        }
        listOf(books, covers).forEach { folder ->
            SystemFileSystem.list(Path(folder)).forEach { SystemFileSystem.delete(it, mustExist = false) }
        }
        journal.clear()
        vocabulary.clear()
        entries.value = null
        searches.value = emptyList()
        figures.value = null
        skipped.value = emptyMap()
        discover.clear()
        devices.clear()
        filtering.value = Filter()
    }

    private fun tidyCovers() {
        val current = entries.value.orEmpty().mapTo(mutableSetOf()) { it.coverName(0) }
        SystemFileSystem
            .list(Path(covers))
            .filter { "${it.name.substringBeforeLast('-')}-0" !in current }
            .forEach { SystemFileSystem.delete(it, mustExist = false) }
    }

    private fun Entry.coverName(width: Int) = "$id-${lastModified.filter { it.isLetterOrDigit() }}-$width"

    private companion object {
        const val ORDER = "order"
        const val CURSOR = "cursor"
        const val DEVICE = "device"
        const val DEVICES = "devices"
        const val QUIET = 5_000L
        const val SEARCHES = "searches"
        const val SKIPPED = "skipped"
        const val STATS = "stats"
        const val TAG = "tag"
        const val STEP = 0.01f
    }
}
