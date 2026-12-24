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
) {
    val signedIn get() = token != null
}

class Catalog internal constructor(
    driver: SqlDriver,
    private val http: HttpClient,
    private val vault: Vault,
    private val books: String,
    private val covers: String,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val table = Database(driver).libraryQueries
    private val changing = Mutex()
    private val jobs = mutableMapOf<Long, Job>()
    private val entries = MutableStateFlow<List<Entry>?>(null)
    private val current = MutableStateFlow(vault.load()?.let { runCatching { json.decodeFromString<Account>(it) }.getOrNull() })
    private val filtering = MutableStateFlow(Filter())
    private val trouble = MutableStateFlow<Problem?>(null)
    private val running = MutableStateFlow(emptyMap<Long, Float>())

    val account: StateFlow<Account?> = current.asStateFlow()
    val filter: StateFlow<Filter> = filtering.asStateFlow()
    val problem: StateFlow<Problem?> = trouble.asStateFlow()
    val downloads: StateFlow<Map<Long, Float>> = running.asStateFlow()
    val shown: StateFlow<List<Entry>?> =
        combine(entries.map { it?.let(::Index) }, filtering) { index, filter -> index?.find(filter) }
            .stateIn(scope, SharingStarted.Eagerly, null)

    init {
        scope.launch(Dispatchers.IO) {
            listOf(books, covers).forEach { SystemFileSystem.createDirectories(Path(it)) }
            table.setting(ORDER).executeAsOneOrNull()?.let { order ->
                filtering.update { filter -> filter.copy(order = Order.entries.firstOrNull { it.name == order } ?: filter.order) }
            }
            changing.withLock { load() }
        }
    }

    fun show(filter: Filter) {
        val before = filtering.value
        filtering.value = filter
        if (before.order != filter.order) scope.launch(Dispatchers.IO) { table.setSetting(ORDER, filter.order.name) }
    }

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
                val next = Account(found, user.id, user.name, token)
                changing.withLock {
                    val before = current.value
                    if (before != null && (before.address != next.address || before.user != next.user)) wipe()
                    keep(next)
                }
                refresh(next)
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

    suspend fun refresh(): Problem? = attempt { refresh(signedIn()) }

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
                table.removeDownload(id)
                SystemFileSystem.delete(Path(books, fileName(id)), mustExist = false)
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
        val name = fileName(entry.id)
        var shown = 0f
        server(account).save("/api/books/${entry.id}/$EPUB", Path(books, name)) { progress ->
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
        val answer = server(account).books(known()?.ifEmpty { null }) ?: return
        val found = answer.answers.map { json.decodeFromJsonElement<Entry>(it).id to it.toString() }
        changing.withLock {
            if (current.value != account) return
            table.transaction {
                table.forgetEntries()
                found.forEach { (id, text) -> table.addEntry(id, text) }
                table.setSetting(TAG, answer.tag.orEmpty())
            }
            load()
            tidyCovers()
        }
    }

    private suspend fun attempt(work: suspend () -> Unit): Problem? =
        withContext(Dispatchers.IO) {
            val found =
                try {
                    work()
                    null
                } catch (refused: Refused) {
                    refused.problem
                }
            if (found == Problem.SignedOut) current.value?.let { keep(it.copy(token = null)) }
            trouble.value = found
            found
        }

    private fun signedIn() = current.value?.takeIf { it.signedIn } ?: throw Refused(Problem.SignedOut)

    private fun server(account: Account) = Server(http, account.address, account.token)

    private fun keep(account: Account?) {
        vault.save(account?.let { json.encodeToString(it) })
        current.value = account
    }

    private fun known() = table.setting(TAG).executeAsOneOrNull()

    private fun load() {
        if (known() == null) return
        entries.value =
            table.entries().executeAsList().map { (answer, file) ->
                json.decodeFromString<Entry>(answer).copy(file = file?.let { Path(books, it).toString() })
            }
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
        entries.value = null
    }

    private fun tidyCovers() {
        val current = entries.value.orEmpty().mapTo(mutableSetOf()) { it.coverName(0) }
        SystemFileSystem
            .list(Path(covers))
            .filter { "${it.name.substringBeforeLast('-')}-0" !in current }
            .forEach { SystemFileSystem.delete(it, mustExist = false) }
    }

    private fun Entry.coverName(width: Int) = "$id-${lastModified.filter { it.isLetterOrDigit() }}-$width"

    private fun fileName(id: Long) = "$id.epub"

    private companion object {
        const val ORDER = "order"
        const val TAG = "tag"
        const val STEP = 0.01f
    }
}
