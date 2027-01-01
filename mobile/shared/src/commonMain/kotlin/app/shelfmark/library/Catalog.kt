package app.shelfmark.library

import app.cash.sqldelight.db.SqlDriver
import app.shelfmark.api.models.AppRequest
import app.shelfmark.api.models.SentDevice
import app.shelfmark.api.models.SentListening
import app.shelfmark.api.models.SentSpan
import app.shelfmark.api.models.Session
import app.shelfmark.api.models.Sync
import app.shelfmark.api.models.UserRole
import app.shelfmark.library.db.Database
import app.shelfmark.library.db.Listening
import app.shelfmark.reader.Look
import app.shelfmark.reader.Shelf
import io.ktor.client.HttpClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.IO
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.serialization.Serializable
import kotlin.time.Clock
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid
import app.shelfmark.library.db.Audiobook as Tape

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

data class PasskeyPage(
    val url: String?,
    val problem: Problem?,
)

class Catalog internal constructor(
    driver: SqlDriver,
    private val http: HttpClient,
    private val vault: Vault,
    private val books: String,
    private val covers: String,
    private val phone: String,
    private val country: String = "us",
    private val offset: () -> Int = { 0 },
    private val unmetered: () -> Boolean = { false },
    private val now: () -> Long = { Clock.System.now().toEpochMilliseconds() },
    private val courier: Courier? = null,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val table = Database(driver).libraryQueries
    private val journal = Journal(table) { id -> find(id)?.format?.takeIf { it != EPUB } }
    private val vocabulary = Vocabulary(table)
    private val listenings = Listenings(table)
    private val changing = Mutex()
    private var asked: Pair<String, AppRequest>? = null
    private val syncing = Mutex()
    private val carrying = Mutex()
    private val dressing = Mutex()
    private val writing = Dispatchers.IO.limitedParallelism(1)
    private var later: Job? = null
    private val jobs = mutableMapOf<Long, Job>()
    private val entries = MutableStateFlow<List<Entry>?>(null)
    private val purchased = MutableStateFlow(emptyList<Entry>())
    private val current = MutableStateFlow(vault.load()?.let { runCatching { json.decodeFromString<Account>(it) }.getOrNull() })
    private val filtering = MutableStateFlow(Filter())
    private val listing = MutableStateFlow(false)
    private val trouble = MutableStateFlow<Problem?>(null)
    private val running = MutableStateFlow(emptyMap<Long, Float>())
    private val searches = MutableStateFlow(emptyList<Search>())
    private val figures = MutableStateFlow<Stats?>(null)
    private val skipped = MutableStateFlow(emptyMap<Long, Set<String>>())
    private val ready = MutableStateFlow(Offline())
    private val uncounted = MutableStateFlow(emptyMap<String, Spent>())
    private var included = emptyMap<String, Spent>()
    private var counted = 0L
    private val look =
        MutableStateFlow(
            table.setting(APPEARANCE).executeAsOneOrNull()?.let { runCatching { json.decodeFromString<Appearance>(it) }.getOrNull() }
                ?: Appearance(),
        )
    private val tuned =
        MutableStateFlow(
            table.setting(READER).executeAsOneOrNull()?.let { runCatching { json.decodeFromString<ReaderSettings>(it) }.getOrNull() }
                ?: ReaderSettings().with(Shelf(books).look(), now()),
        )
    private val reminding =
        MutableStateFlow(
            table.setting(REMINDER).executeAsOneOrNull()?.let { runCatching { json.decodeFromString<DailyReminder>(it) }.getOrNull() }
                ?: DailyReminder(),
        )
    private val duty =
        MutableStateFlow(
            table.setting(DUTY).executeAsOneOrNull()?.let { runCatching { json.decodeFromString<WatchDuty>(it) }.getOrNull() }
                ?: WatchDuty(),
        )
    private val today = MutableStateFlow(day(now(), offset()))
    private val release = MutableStateFlow(table.setting(SERVER).executeAsOneOrNull())
    private val voicing = MutableStateFlow(table.setting(VOICE).executeAsOneOrNull()?.toFloatOrNull() ?: 1f)
    private var pace = 1f
    private var reached: Server? = null
    private val index = entries.map { it?.let(::Index) }.stateIn(scope, SharingStarted.Eagerly, null)

    val account: StateFlow<Account?> = current.asStateFlow()
    val serverVersion: StateFlow<String?> = release.asStateFlow()
    val filter: StateFlow<Filter> = filtering.asStateFlow()
    val problem: StateFlow<Problem?> = trouble.asStateFlow()
    val spots: StateFlow<Map<Long, Spot>> = journal.spots
    val marks: StateFlow<Map<Long, List<Marking>>> = journal.marks
    val words: StateFlow<List<Vocable>> = vocabulary.words
    val heard: StateFlow<Map<Long, Heard>> = listenings.heard
    val stats: StateFlow<Stats?> = figures.asStateFlow()
    val downloads: StateFlow<Map<Long, Float>> = running.asStateFlow()
    val shown: StateFlow<List<Entry>?> =
        combine(index, filtering, searches) { index, filter, searches -> index?.find(filter, searches) }
            .stateIn(scope, SharingStarted.Eagerly, null)
    val choices: StateFlow<List<Choice>> =
        combine(index, searches) { index, searches -> index?.choices.orEmpty() + searches.map { Choice(Pick(Kind.Saved, it.name)) } }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())

    val started: StateFlow<List<Started>> =
        combine(entries, spots, heard) { all, spots, heard -> started(all.orEmpty(), spots, heard) }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())
    val lanes: StateFlow<List<Lined>> =
        combine(entries, started) { all, started -> lanes(all.orEmpty(), started) }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())
    val highlights: StateFlow<List<Marked>> =
        combine(entries, marks) { all, marks -> highlights(all.orEmpty(), marks) }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())
    val remembered: StateFlow<Marking?> =
        combine(highlights, today) { all, today -> all.flatMap { it.marks }.ofTheDay(today) }
            .stateIn(scope, SharingStarted.Eagerly, null)
    val isList: StateFlow<Boolean> = listing.asStateFlow()
    val appearance: StateFlow<Appearance> = look.asStateFlow()
    val reader: StateFlow<ReaderSettings> = tuned.asStateFlow()
    val reminder: StateFlow<DailyReminder> = reminding.asStateFlow()
    val offline: StateFlow<Offline> = ready.asStateFlow()
    val saved: StateFlow<List<Saved>> =
        entries.map { saved(it.orEmpty()) }.flowOn(Dispatchers.IO).stateIn(scope, SharingStarted.Eagerly, emptyList())
    val purchases: StateFlow<List<Entry>> = purchased.asStateFlow()
    val hasAudio: StateFlow<Boolean> =
        entries.map { all -> all.orEmpty().any { it.playable } }.stateIn(scope, SharingStarted.Eagerly, false)

    val glimpses: Flow<Glimpse> =
        combine(started, figures, uncounted, look, current) { _ -> }
            .conflate()
            .map {
                delay(BRIEFLY)
                glimpse()
            }.distinctUntilChanged()

    private val shelved: Flow<Pair<Carried, Long>> =
        combine(duty, entries, running) { duty, _, _ -> entries.value?.let { carried(it, running.value, duty) to duty.done } }
            .filterNotNull()
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)
    val carried: Flow<Carried> = shelved.map { it.first }.distinctUntilChanged()
    val news: Flow<String> =
        combine(shelved, current) { (carried, done), account -> account?.let { WatchNews(it.owner, done, carried.states) } }
            .filterNotNull()
            .distinctUntilChanged()
            .map { json.encodeToString(it.copy(at = now())) }

    val discover = Discover(::reach, ::keep) { refresh() }
    val devices = Devices(::reach) { keep(DEVICES, it) }
    val inside = Inside(::reach)
    val watch =
        WatchShelf(child(), account, table.setting(ORDERS).executeAsOneOrNull(), now) { orders ->
            scope.launch(writing) { changing.withLock { keep(ORDERS, orders) } }
        }

    val imports = Imports(scope, ::tell) { refresh() }
    val people = People(::tell)
    val audible = Audible(country, child(), ::ask) { refresh() }
    val audioFolders = AudioFolders(child(), ::ask) { refresh() }

    val car = Car(account, entries, heard)
    val player = Player(recorder(), CoroutineScope(SupervisorJob() + Dispatchers.Main), now)
    val voiceSpeed: StateFlow<Float> = voicing.asStateFlow()
    val voiceSpeeds = player.speeds.filter { it <= FASTEST }

    init {
        scope.launch(Dispatchers.IO) {
            listOf(books, covers).forEach { SystemFileSystem.createDirectories(Path(it)) }
            table.setting(ORDER).executeAsOneOrNull()?.let { order ->
                filtering.update { filter -> filter.copy(order = Order.entries.firstOrNull { it.name == order } ?: filter.order) }
            }
            listing.value = table.setting(LIST).executeAsOneOrNull() == "true"
            changing.withLock {
                table.setting(SEARCHES).executeAsOneOrNull()?.let { searches.value = json.decodeFromString(it) }
                figures.value =
                    table.setting(STATS).executeAsOneOrNull()?.let { runCatching { json.decodeFromString<Stats>(it) }.getOrNull() }
                discover.load(
                    table.setting(Discover.COUNTRY).executeAsOneOrNull() ?: country,
                    table.setting(Discover.WISHES).executeAsOneOrNull(),
                )
                table.setting(SKIPPED).executeAsOneOrNull()?.let { skipped.value = json.decodeFromString(it) }
                table.setting(OFFLINE).executeAsOneOrNull()?.let { ready.value = json.decodeFromString(it) }
                devices.load(table.setting(DEVICES).executeAsOneOrNull())
                journal.load()
                vocabulary.load()
                listenings.load()
                table.setting(SPEED).executeAsOneOrNull()?.let { pace = it.toFloatOrNull() ?: pace }
                load()
            }
            if (courier != null) saveWantedAudio()
        }
    }

    internal suspend fun close() = scope.coroutineContext.job.cancelAndJoin()

    fun show(filter: Filter) {
        val before = filtering.value
        filtering.value = filter
        if (before.order != filter.order) scope.launch(Dispatchers.IO) { table.setSetting(ORDER, filter.order.name) }
    }

    fun show(lane: Lane) {
        val all = lane.all ?: return
        show(if (lane == Lane.Added) all else all.copy(order = filtering.value.order))
    }

    fun showList(on: Boolean) {
        listing.value = on
        scope.launch(Dispatchers.IO) { table.setSetting(LIST, on.toString()) }
    }

    fun books(pick: Pick): Flow<List<Entry>?> {
        val order = if (pick.kind == Kind.Authors) Order.Author else Order.Title
        return combine(index, searches) { index, searches -> index?.find(Filter(order = order, pick = pick), searches) }
            .distinctUntilChanged()
    }

    fun audiobooks(search: String): Flow<List<Entry>> =
        combine(index, started) { index, started ->
            val recent = started.filter { it.listens }.map { it.entry.id }
            index
                ?.find(Filter(search, Order.Added, scope = Scope.Audiobooks))
                ?.sortedBy { entry -> recent.indexOf(entry.id).takeIf { it >= 0 } ?: recent.size }
        }.filterNotNull().distinctUntilChanged()

    suspend fun load(pick: Pick): Problem? = if (pick.kind == Kind.Saved) attempt { find(pick.name, signedIn()) } else null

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

    fun suggest(search: String): List<Choice> =
        if (search.isBlank()) emptyList() else SUGGESTED.flatMap { kind -> find(kind, search).take(MOST) }

    fun find(id: Long): Entry? = entries.value?.find { it.id == id }

    fun find(volume: Volume): Entry? = find(volume.entry.id)?.takeIf { it.format == volume.format }

    fun find(heard: AudiobookHeard): Entry? = entries.value?.find { it.audiobookId == heard.audiobookId }

    fun timeLeft(id: Long): String? {
        val place = spots.value[id]?.place ?: return null
        val minutes = reading(id).outlook(emptyList(), place.totalProgression).bookMinutes ?: return null
        return "About ${duration(minutes * 60L)} left"
    }

    fun editing(entry: Entry) = Editing(entry, ::tell, { refresh() }) { kind, search -> find(kind, search).map { it.pick.name } }

    suspend fun delete(entry: Entry): String? =
        withContext(NonCancellable) {
            tell { it.delete(entry.id) }.also {
                if (it == null) {
                    removeDownload(entry.id)
                    refresh()
                }
            }
        }

    fun entry(id: Long): Flow<Entry?> = entries.map { all -> all?.find { it.id == id } }.distinctUntilChanged()

    suspend fun signIn(
        address: String,
        name: String,
        password: String,
        code: String? = null,
    ): Problem? =
        enter {
            val found = serverAt(address)
            found to Server(http, found).login(name.trim(), password, code?.trim())
        }

    suspend fun passkeyPage(address: String): PasskeyPage {
        val refused =
            run {
                val found = serverAt(address)
                asked = found to Server(http, found).startPasskey()
            }
        val (found, request) = asked?.takeIf { refused == null } ?: return PasskeyPage(null, refused?.problem)
        return PasskeyPage("$found/app?request=${request.id}", null)
    }

    suspend fun finishPasskey(code: String): Problem? =
        enter {
            val (found, request) = asked ?: throw Refused(Problem.Failed)
            asked = null
            found to Server(http, found).finishPasskey(request, code)
        }

    private suspend fun serverAt(address: String): String {
        val (found, session) = Server(http, address.toAddress()).session()
        when {
            session.auth != "accounts" -> throw Refused(Problem.Proxy)
            session.setup -> throw Refused(Problem.NotSetUp)
        }
        return found
    }

    private suspend fun enter(knock: suspend () -> Pair<String, String>): Problem? {
        player.close()
        return withContext(NonCancellable) {
            attempt {
                val (found, token) = knock()
                val user = Server(http, found, token).session().second.user ?: throw Refused(Problem.Failed)
                val next = Account(found, user.id, user.name, token, user.role == UserRole.admin)
                changing.withLock {
                    val before = current.value
                    if (before != null && (before.address != next.address || before.user != next.user)) wipe()
                    keep(next)
                }
                refresh(next)
            }.also {
                sync()
                dress()
                prepare()
                devices.refresh()
            }
        }
    }

    fun handover(): String? = current.value?.let { json.encodeToString(it) }

    suspend fun follow(handover: String) {
        val next = if (handover.isEmpty()) null else runCatching { json.decodeFromString<Account>(handover) }.getOrNull() ?: return
        val before = current.value
        if (next == before) return
        val stays = before != null && next?.address == before.address && next.user == before.user
        if (!stays) player.close()
        withContext(Dispatchers.IO + NonCancellable) {
            changing.withLock {
                if (before != null && !stays) wipe()
                keep(next)
            }
        }
        if (next != null) refresh()
    }

    suspend fun carry(letter: String) {
        val orders = WatchShelf.read(letter) ?: return
        val unknown =
            withContext(Dispatchers.IO + NonCancellable) {
                carrying.withLock {
                    val open = orders.filter { it.number > duty.value.done }.sortedBy { it.number }
                    for (order in open) {
                        if (order.stays) bring(order.audiobook) else leave(order.audiobook)
                        note { it.copy(done = order.number) }
                    }
                    open.any { order -> order.stays && entries.value.orEmpty().none { it.audiobookId == order.audiobook } }
                }
            }
        if (unknown) refresh() else resumeDownloads()
    }

    private suspend fun bring(id: Long) {
        note { it.copy(failed = if (hasRoom(id)) it.failed - id else it.failed + id) }
        if (id in duty.value.failed) return
        changing.withLock {
            val before = table.audiobook(id).executeAsOneOrNull()
            if (before?.saved == 1L) return
            table.setAudiobook(before?.copy(wanted = 1) ?: Tape(id, "", 1, 0))
        }
    }

    private suspend fun leave(id: Long) {
        note { it.copy(failed = it.failed - id) }
        if (-id in running.value) cancelDownload(-id) else removeAudio(id)
    }

    private suspend fun note(change: (WatchDuty) -> WatchDuty) {
        val before = duty.value
        duty.update(change)
        if (duty.value != before) changing.withLock { keep(DUTY, json.encodeToString(duty.value)) }
    }

    private fun carried(
        entries: List<Entry>,
        running: Map<Long, Float>,
        duty: WatchDuty,
    ) = Carried(
        duty.failed.associateWith { OnWatch.Failed } +
            table.wantedAudiobooks().executeAsList().associateWith { OnWatch.Waiting } +
            running.keys.filter { it < 0 }.associate { -it to OnWatch.Coming } +
            entries.filter { it.audioSaved }.mapNotNull { it.audiobookId }.associateWith { OnWatch.There },
    )

    fun hasRoom(entry: Entry) = entry.audiobookId?.let(::hasRoom) ?: true

    private fun hasRoom(id: Long): Boolean {
        val free = courier?.room() ?: return true
        val coming = table.wantedAudiobooks().executeAsList() + id
        val size =
            entries.value
                .orEmpty()
                .filter { it.audiobookId in coming }
                .distinctBy { it.audiobookId }
                .sumOf { it.audio?.size ?: 0 }
        return free - size > SPARE
    }

    suspend fun signOut() {
        val before = current.value ?: return
        player.close()
        settle()
        withContext(Dispatchers.IO + NonCancellable) {
            changing.withLock {
                wipe()
                keep(null)
            }
            runCatching { server(before).logout() }
        }
    }

    suspend fun refresh(): Problem? {
        today.value = day(now(), offset())
        return attempt { refresh(signedIn()) }.also {
            sync()
            dress()
            prepare()
            devices.refresh()
        }
    }

    suspend fun checkServer() {
        run {
            val account = current.value ?: return@run
            meet(account, server(account).session().second)
        }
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
                    begin(id, read.start)
                }
            },
            skipped = skipped.value[id].orEmpty(),
            onSkip = { chapters ->
                skipped.update { it + (id to chapters) }
                scope.launch(writing) { changing.withLock { keep(SKIPPED, json.encodeToString(skipped.value)) } }
            },
            onCount = { pages -> write { journal.measure(id, pages) } },
        )

    private fun begin(
        id: Long,
        at: Long,
    ) {
        val entry = find(id) ?: return
        if (entry.state == null || entry.state == Status.Want) rate(entry, Status.Reading.sent, null, at)
    }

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

    @OptIn(ExperimentalUuidApi::class)
    fun highlight(
        book: Long,
        quote: Quote,
        over: List<String>,
        ink: Ink?,
    ): String {
        val old = marks.value[book].orEmpty().filter { it.id in over }
        val color = ink ?: old.firstOrNull()?.ink ?: this.ink
        val same = old.singleOrNull()?.takeIf { it.text.flat() == quote.text.flat() }
        if (same != null) {
            if (same.ink != color) change(same.copy(ink = color))
            return same.id
        }
        val id = Uuid.random().toHexString()
        write { journal.add(id, book, quote, color, now(), old) }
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

    private suspend fun settle() {
        withTimeoutOrNull(PATIENCE) { scope.launch { sync() }.join() }
    }

    private fun write(
        send: Boolean = true,
        change: () -> Unit,
    ) {
        scope.launch(writing) {
            changing.withLock { change() }
            if (!send) return@launch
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
            val listened = listenings.waiting()
            val tuning = tuned.value
            val sent =
                Sync(
                    device = SentDevice(id, phone),
                    sentAt = now(),
                    cursor = table.setting(CURSOR).executeAsOneOrNull(),
                    positions = journal.positions(),
                    spans = spans,
                    statuses = journal.statuses(),
                    annotations = annotations,
                    words = words,
                    audio = true,
                    listened = listened,
                    settings = tuning.sent(),
                    books = (spans.map { it.book } + listOfNotNull(opened)).distinct(),
                )
            val news = server(account).sync(sent)
            changing.withLock {
                if (current.value != account) return
                uncounted.update { it + spent(spans, listened) }
                journal.keep(sent, news)
                news.words?.let { vocabulary.keep(words, it) }
                news.listened?.let { listenings.keep(listened, it) }
                news.settings?.let { found ->
                    tuned.update { it.following(tuning, found) }
                    keep(READER, json.encodeToString(tuned.value))
                }
                entries.update { it?.let(journal::rated) }
                table.setSetting(CURSOR, news.cursor)
            }
        } while (news.more || spans.size == 500 || news.listened != null && listOf(annotations, words, listened).any { it.size == 200 })
    }

    suspend fun refreshStats(): Problem? {
        sync()
        return attempt { count(signedIn()) }
    }

    fun isToday(stats: Stats) = stats.today == day(now(), offset())

    suspend fun setGoals(goals: List<Goal>): Problem? =
        attempt {
            val account = signedIn()
            server(account).setGoals(goals.associate { it.kind.sent to it.amount })
            count(account)
        }

    private suspend fun count(account: Account) {
        counted = now()
        val known = uncounted.value
        val found = server(account).stats(offset())
        changing.withLock {
            if (current.value != account) return
            table.setSetting(STATS, json.encodeToString(found))
            included += known
            uncounted.update { it.filter { (id, spent) -> known[id] != spent } }
            figures.value = found
        }
    }

    private fun spent(
        read: List<SentSpan>,
        listened: List<SentListening>,
    ) = read.associate { it.id to Spent(day(it.start, offset()), it.seconds.toLong()) } +
        listened.associate { it.id to Spent(day(it.start, offset()), (it.seconds ?: 0.0).toLong()) }

    suspend fun glimpse(): Glimpse =
        withContext(Dispatchers.IO) {
            awaitEntries()
            withContext(writing) {}
            changing.withLock {
                val book = started(entries.value.orEmpty(), spots.value, heard.value).firstOrNull()
                val more =
                    (uncounted.value + spent(journal.spans(), listenings.waiting())).map { (id, spent) ->
                        spent.copy(seconds = spent.seconds - (included[id]?.seconds ?: 0))
                    }
                Glimpse(
                    hasAccount = current.value != null,
                    book = book,
                    left = book?.takeIf { !it.listens }?.let { timeLeft(it.entry.id) },
                    days = tallies(figures.value, more, day(now(), offset())),
                    appearance = look.value,
                )
            }
        }

    private suspend fun awaitEntries() {
        if (current.value != null) withTimeoutOrNull(PATIENCE) { entries.filterNotNull().first() }
    }

    suspend fun freshen() {
        if (current.value?.signedIn != true) return
        awaitEntries()
        if (now() - counted < FRESH) return
        counted = now()
        sync()
        run {
            val account = signedIn()
            server(account).books(known()?.ifEmpty { null })?.let { keep(it, account) }
            count(account)
        }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    fun about(id: Long): Flow<String> = entry(id).map { it?.lastModified }.distinctUntilChanged().flatMapLatest { text(id) }

    private fun text(id: Long): Flow<String> =
        flow {
            table.about(id).executeAsOneOrNull()?.let { emit(it) }
            val text =
                try {
                    if (id < 0) audiobook(-id).description.orEmpty() else server(signedIn()).about(id)
                } catch (_: Refused) {
                    return@flow
                }.withoutTags()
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
                val account = current.value?.takeIf { it.signedIn && entry.pictured } ?: return@withContext null
                try {
                    server(account).save("/api/v1/covers/${entry.cover}?w=$width", file)
                } catch (_: Refused) {
                    return@withContext null
                }
            }
            file.toString()
        }

    fun setVoiceSpeed(speed: Float) {
        voicing.value = speed
        scope.launch(writing) { changing.withLock { keep(VOICE, speed.toString()) } }
    }

    fun setReminder(reminder: DailyReminder) {
        reminding.value = reminder
        scope.launch(writing) { changing.withLock { keep(REMINDER, json.encodeToString(reminder)) } }
    }

    fun hasReadToday(): Boolean {
        val last = (spots.value.values.map { it.at } + heard.value.values.map { it.at }).maxOrNull() ?: return false
        return day(last, offset()) == day(now(), offset())
    }

    fun nudge(): String = started(entries.value.orEmpty(), spots.value, heard.value).firstOrNull()?.label ?: "Open a book for a few minutes"

    suspend fun missed(): String? {
        entries.filterNotNull().first()
        settle()
        return if (hasReadToday()) null else nudge()
    }

    fun setAppearance(appearance: Appearance) {
        look.value = appearance.copy(waiting = true)
        scope.launch(writing) { changing.withLock { keep(APPEARANCE, json.encodeToString(look.value)) } }
        scope.launch { dress() }
    }

    private suspend fun dress() =
        dressing.withLock {
            run {
                val account = signedIn()
                val own = look.value
                if (!own.shared) return@run
                val answer = server(account).appearance()
                if (own.waiting) server(account).setAppearance(own.sent(answer))
                changing.withLock {
                    if (current.value != account || look.value != own) return@run
                    look.value = if (own.waiting) own.copy(waiting = false) else own.following(answer ?: return@run)
                    keep(APPEARANCE, json.encodeToString(look.value))
                }
            }
        }

    fun setLook(look: Look) = tune { it.with(look, now()) }

    fun resetLook() = setLook(Look())

    fun shareLook(on: Boolean) = tune { it.sharing(on, now()) }

    private fun tune(change: (ReaderSettings) -> ReaderSettings) {
        tuned.update(change)
        write { keep(READER, json.encodeToString(tuned.value)) }
    }

    fun setOffline(on: Boolean) {
        remember { it.copy(on = on) }
        prepare()
    }

    private fun remember(change: (Offline) -> Offline) {
        ready.update(change)
        scope.launch(writing) { changing.withLock { keep(OFFLINE, json.encodeToString(ready.value)) } }
    }

    private fun prepare() {
        scope.launch(Dispatchers.IO) {
            if (!ready.value.on) return@launch
            val all = entries.value ?: return@launch
            ready.value.finished(all, spots.value, now()).forEach { discard(it.id) }
            for (entry in ready.value.missing(all, started(all, spots.value, heard.value))) {
                if (!unmetered()) break
                val current = find(entry.id) ?: break
                if (current.file != null) continue
                start(entry.id, quiet = true) {
                    save(current, it)
                    remember { offline -> offline.fetch(entry.id) }
                }?.join()
            }
        }
    }

    private fun saved(entries: List<Entry>) =
        entries
            .flatMap { entry ->
                val file = entry.file?.let { SystemFileSystem.metadataOrNull(Path(it)) }
                listOfNotNull(
                    file?.let { Saved(entry, it.size) },
                    entry.audio?.takeIf { entry.audioSaved }?.let { Saved(entry, it.size, listens = true) },
                )
            }.sortedByDescending { it.size }

    suspend fun remove(saved: Saved) = if (saved.listens) removeAudio(saved.entry) else removeDownload(saved.entry.id)

    suspend fun removeDownloads() = saved.value.forEach { remove(it) }

    suspend fun download(entry: Entry): String? {
        remember { it.ask(entry.id) }
        start(entry.id) { save(entry, it) }?.join()
        return entries.value?.find { it.id == entry.id }?.file
    }

    fun cancelDownload(id: Long) {
        val job = jobs[id] ?: return
        job.cancel()
        if (id > 0) {
            remember { it.drop(id) }
        } else {
            jobs[id] =
                scope.launch(Dispatchers.IO) {
                    job.join()
                    forgetAudio(-id)
                }
        }
    }

    fun downloadAudio(entry: Entry) {
        val id = entry.audiobookId ?: return
        start(-id) { saveAudio(id, it) }
    }

    suspend fun removeAudio(entry: Entry) = entry.audiobookId?.let { removeAudio(it) } ?: Unit

    private suspend fun removeAudio(id: Long) {
        if (player.playing.value
                ?.entry
                ?.audiobookId == id
        ) {
            player.close()
        }
        withContext(Dispatchers.IO) { forgetAudio(id) }
    }

    private suspend fun forgetAudio(id: Long) =
        changing.withLock {
            table.removeAudiobook(id)
            courier?.forget(Audiobook.prefix(id))
            SystemFileSystem
                .list(Path(books))
                .filter { it.name.startsWith(Audiobook.prefix(id)) }
                .forEach { SystemFileSystem.delete(it, mustExist = false) }
            load()
        }

    private suspend fun audiobook(id: Long): Audiobook {
        val before = table.audiobook(id).executeAsOneOrNull()
        val known = before?.answer?.ifEmpty { null }
        if (known != null && (before.saved == 1L || courier != null && before.wanted == 1L)) return json.decodeFromString(known)
        val account = signedIn()
        val found =
            try {
                server(account).audiobook(id)
            } catch (refused: Refused) {
                return json.decodeFromString(known ?: throw refused)
            }
        val answer = json.encodeToString(found)
        changing.withLock {
            if (current.value?.user == account.user) table.setAudiobook(before?.copy(answer = answer) ?: Tape(id, answer, 0, 0))
        }
        return found
    }

    private suspend fun saveAudio(
        id: Long,
        account: Account,
    ) {
        note { it.copy(failed = it.failed - id) }
        try {
            fetchAudio(id, account)
        } catch (refused: Refused) {
            if (refused.problem == Problem.Failed) {
                table.audiobook(id).executeAsOneOrNull()?.let { table.setAudiobook(it.copy(wanted = 0)) }
                if (courier != null) note { it.copy(failed = it.failed + id) }
            }
            throw refused
        }
    }

    private suspend fun fetchAudio(
        id: Long,
        account: Account,
    ) {
        val book = audiobook(id)
        val wanted = table.audiobook(id).executeAsOne().copy(wanted = 1)
        table.setAudiobook(wanted)
        val total = book.sounds.sumOf { it.size }.toFloat()
        var shown = 0f
        val show = { bytes: Float ->
            val progress = bytes / total
            if (progress - shown >= STEP) {
                shown = progress
                running.update { it + (-id to progress) }
            }
        }
        if (courier != null) {
            val pieces = book.sounds.mapIndexed { n, sound -> Piece(account.address + book.path(n), book.name(n), sound.size) }
            courier.bring(pieces, "$COOKIE=${account.token}") { show(it.toFloat()) }
        } else {
            var done = 0L
            book.sounds.forEachIndexed { n, sound ->
                val target = Path(books, book.name(n))
                if (!SystemFileSystem.exists(target)) {
                    server(account).save(book.path(n), target, sound.size) { part -> show(done + part * sound.size) }
                }
                done += sound.size
            }
        }
        changing.withLock {
            if (current.value?.user != account.user) return
            table.setAudiobook(wanted.copy(saved = if (book.sounds.isEmpty()) 0 else 1))
            load()
        }
    }

    private fun saveWantedAudio() = table.wantedAudiobooks().executeAsList().forEach { id -> start(-id) { saveAudio(id, it) } }

    suspend fun resumeDownloads() = withContext(Dispatchers.IO) { saveWantedAudio() }

    suspend fun settleDownloads() {
        withTimeoutOrNull(DELIVERY) { running.first { it.isEmpty() } }
    }

    fun hasUnsent() = listenings.waiting().isNotEmpty()

    fun hasWaitingDownloads() = table.wantedAudiobooks().executeAsList().any { -it !in running.value }

    private fun recorder() =
        object : Recorder {
            override suspend fun sound(entry: Entry): Sound {
                var found: Sound? = null
                this@Catalog.run { found = load(entry) }?.let { throw it }
                return found ?: throw Refused(Problem.Failed)
            }

            override suspend fun refresh() = settle()

            override fun heard(audiobook: Long) = listenings.heard.value[audiobook]

            override fun save(
                listening: Listening,
                entry: Entry,
                send: Boolean,
            ) = write(send) {
                listenings.save(listening)
                begin(entry.id, listening.start)
            }

            override fun finish(entry: Entry) {
                if (find(entry.id)?.state != Status.Read) setStatus(entry, Status.Read)
            }

            override var speed
                get() = pace
                set(speed) {
                    pace = speed
                    scope.launch(Dispatchers.IO) { table.setSetting(SPEED, speed.toString()) }
                }
        }

    private suspend fun load(entry: Entry): Sound {
        val book = audiobook(entry.audiobookId ?: throw Refused(Problem.Failed))
        if (book.sounds.isEmpty()) throw Refused(Problem.Failed)
        val account = current.value
        val tracks =
            book.tracks { n ->
                val file = Path(books, book.name(n))
                if (SystemFileSystem.exists(file)) file.toString() else account?.address + book.path(n)
            }
        val cookie = account?.token?.let { "$COOKIE=$it" }
        return Sound(entry.title, entry.byline, cover(entry, 800), cookie, tracks, book.sections(), book.duration)
    }

    suspend fun removeDownload(id: Long) {
        remember { it.drop(id) }
        discard(id)
    }

    private suspend fun discard(id: Long) =
        withContext(Dispatchers.IO) {
            changing.withLock {
                val file = find(id)?.file
                table.removeDownload(id)
                if (file != null) SystemFileSystem.delete(Path(file), mustExist = false)
                load()
            }
        }

    private fun start(
        id: Long,
        quiet: Boolean = false,
        work: suspend (Account) -> Unit,
    ): Job? {
        if (id in running.value) return jobs[id]
        running.update { it + (id to 0f) }
        val before = jobs[id]
        val job =
            scope.launch(Dispatchers.IO) {
                before?.join()
                if (quiet) run { work(signedIn()) } else attempt { work(signedIn()) }
            }
        job.invokeOnCompletion { running.update { it - id } }
        jobs[id] = job
        return job
    }

    private suspend fun save(
        entry: Entry,
        account: Account,
    ) {
        val format = entry.format ?: return
        val name = "${entry.id}.${format.lowercase()}"
        var shown = 0f
        server(account).save("/api/v1/books/${entry.id}/$format", Path(books, name)) { progress ->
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
            keep(found.map { (name, query) -> searches.value.find { it.name == name && it.query == query } ?: Search(name, query) })
        }
        saveWantedAudio()
        val session = server(account).session().second
        meet(account, session)
        session.user?.let { user ->
            changing.withLock {
                if (current.value == account) keep(account.copy(name = user.name, isAdmin = user.role == UserRole.admin))
            }
        }
    }

    private suspend fun meet(
        account: Account,
        session: Session,
    ) = changing.withLock {
        if (current.value != account) return@withLock
        release.value = session.version
        keep(SERVER, session.version)
    }

    private suspend fun find(
        name: String,
        account: Account,
    ) {
        val wanted = searches.value.find { it.name == name } ?: return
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
        found: Books,
        account: Account,
    ) {
        changing.withLock {
            if (current.value != account) return
            table.transaction {
                table.forgetEntries()
                found.entries.forEach { table.addEntry(it.id, json.encodeToString(it)) }
                table.setSetting(TAG, found.tag.orEmpty())
                table.removeSentStatuses()
            }
            load()
            tidyCovers()
        }
    }

    private suspend fun attempt(work: suspend () -> Unit): Problem? = run(work)?.problem.also { trouble.value = it }

    private suspend fun ask(work: suspend (Server) -> Unit): Refused? = run { work(server(signedIn())) }

    private suspend fun reach(work: suspend (Server) -> Unit): Problem? = ask(work)?.problem

    private suspend fun tell(work: suspend (Server) -> Unit): String? = ask(work)?.text

    private suspend fun run(work: suspend () -> Unit): Refused? =
        withContext(Dispatchers.IO) {
            val found =
                try {
                    work()
                    null
                } catch (refused: Refused) {
                    refused
                }
            if (found?.problem == Problem.SignedOut) current.value?.let { keep(it.copy(token = null)) }
            found
        }

    private fun child() = CoroutineScope(SupervisorJob(scope.coroutineContext.job) + Dispatchers.Default)

    private fun signedIn() = current.value?.takeIf { it.signedIn } ?: throw Refused(Problem.SignedOut)

    private fun server(account: Account) =
        reached?.takeIf { it.address == account.address && it.token == account.token }
            ?: Server(http, account.address, account.token).also { reached = it }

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
        val saved =
            table
                .audiobooks()
                .executeAsList()
                .filter { it.saved == 1L }
                .mapTo(mutableSetOf()) { it.id }
        val found =
            table.entries().executeAsList().map { (answer, file) ->
                val entry = json.decodeFromString<Entry>(answer)
                entry.copy(file = file?.let { Path(books, it).toString() }, audioSaved = entry.audiobookId in saved)
            }
        val paired = found.mapNotNullTo(mutableSetOf()) { entry -> entry.audiobookId.takeIf { !entry.isAudiobook } }
        purchased.value = found.filter { it.audio?.state == REMOTE && !(it.isAudiobook && it.audiobookId in paired) }
        entries.value = journal.rated(found.filter { !it.isAudiobook || it.playable && it.audiobookId !in paired })
    }

    private fun wipe() {
        jobs.values.forEach { it.cancel() }
        courier?.forget("")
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
        listenings.clear()
        entries.value = null
        release.value = null
        searches.value = emptyList()
        figures.value = null
        uncounted.value = emptyMap()
        included = emptyMap()
        counted = 0
        skipped.value = emptyMap()
        ready.value = Offline()
        look.value = Appearance()
        tuned.value = ReaderSettings()
        reminding.value = DailyReminder()
        duty.value = WatchDuty()
        watch.clear()
        discover.clear()
        devices.clear()
        inside.clear()
        imports.clear()
        people.clear()
        audible.clear()
        audioFolders.clear()
        purchased.value = emptyList()
        filtering.value = Filter()
        listing.value = false
    }

    private fun tidyCovers() {
        val current = (entries.value.orEmpty() + purchased.value).mapTo(mutableSetOf()) { it.coverName(0) }
        SystemFileSystem
            .list(Path(covers))
            .filter { "${it.name.substringBeforeLast('-')}-0" !in current }
            .forEach { SystemFileSystem.delete(it, mustExist = false) }
    }

    private fun Entry.coverName(width: Int) = "$id-${lastModified.filter { it.isLetterOrDigit() }}-$width"

    private companion object {
        const val BRIEFLY = 10_000L
        const val FRESH = 1_800_000L
        const val LIST = "list"
        const val MOST = 3
        const val ORDER = "order"
        const val ORDERS = "orders"
        const val OFFLINE = "offline"
        const val CURSOR = "cursor"
        const val DEVICE = "device"
        const val DEVICES = "devices"
        const val DELIVERY = 10_000L
        const val DUTY = "duty"
        const val QUIET = 5_000L
        const val SEARCHES = "searches"
        const val SERVER = "server"
        const val SKIPPED = "skipped"
        const val READER = "reader"
        const val REMINDER = "reminder"
        const val PATIENCE = 3_000L
        const val SPARE = 200_000_000L
        const val SPEED = "speed"
        const val STATS = "stats"
        const val TAG = "tag"
        const val VOICE = "voice"
        const val FASTEST = 2f
        const val STEP = 0.01f
        val SUGGESTED = listOf(Kind.Authors, Kind.Series, Kind.Tags)
    }
}
