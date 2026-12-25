package app.shelfmark.library

import io.ktor.http.Url
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.decodeFromJsonElement
import kotlin.time.Instant

private const val OLD = "pre-amazon - "

enum class Market(
    internal val key: String,
    val label: String,
    val site: String,
) {
    UnitedStates("us", "United States", "audible.com"),
    UnitedKingdom("uk", "United Kingdom", "audible.co.uk"),
    Germany("germany", "Germany", "audible.de"),
    France("france", "France", "audible.fr"),
    Canada("canada", "Canada", "audible.ca"),
    Australia("australia", "Australia", "audible.com.au"),
    Italy("italy", "Italy", "audible.it"),
    Spain("spain", "Spain", "audible.es"),
    India("india", "India", "audible.in"),
    Japan("japan", "Japan", "audible.co.jp"),
    Brazil("brazil", "Brazil", "audible.com.br"),
    ;

    internal companion object {
        fun of(locale: String) = entries.find { it.key == locale.removePrefix(OLD) }

        fun near(country: String) =
            when (country) {
                "gb", "ie" -> UnitedKingdom
                "de", "at", "ch", "li" -> Germany
                "fr", "be", "lu" -> France
                "ca" -> Canada
                "au", "nz" -> Australia
                "it" -> Italy
                "es" -> Spain
                "in" -> India
                "jp" -> Japan
                "br" -> Brazil
                else -> UnitedStates
            }
    }
}

@Serializable
data class AudibleAccount(
    val key: String,
    val name: String,
    private val email: String? = null,
    internal val locale: String,
    val problem: String? = null,
) {
    val facts: String
        get() {
            val market = Market.of(locale)?.label ?: locale
            return listOfNotNull(
                email.takeIf { it != name },
                market + if (locale.startsWith(OLD)) " (pre-Amazon)" else "",
            ).joinToString(" · ")
        }
    val removal get() =
        Fact(
            "Remove $name?",
            "Its titles that are not downloaded are removed from Shelfmark. Your downloaded audiobooks and your files are not touched.",
        )
}

@Serializable
data class AudibleStatus(
    private val source: String? = null,
    val accounts: List<AudibleAccount> = emptyList(),
    val error: String? = null,
    private val lastSync: String? = null,
    private val titles: Long = 0,
    private val notDownloaded: Long = 0,
) {
    val isConnected get() = source != null
    val synced get() = lastSync?.let(Instant::parseOrNull)?.toEpochMilliseconds()
    val facts get() = "${count(titles, "title")} in your Audible library, ${grouped(notDownloaded)} not downloaded"
    internal val market get() = accounts.firstNotNullOfOrNull { Market.of(it.locale) }
    val disconnecting get() =
        Fact(
            "Disconnect from Audible?",
            "Titles that are not downloaded are removed from Shelfmark. Your downloaded audiobooks and your files are not touched.",
        )
}

@Serializable
data class AudibleFolder(
    val rootId: Long,
    val label: String,
    val path: String,
    internal val available: Boolean = true,
)

@Serializable
data class AudibleFolders(
    private val rootId: Long? = null,
    val choices: List<AudibleFolder> = emptyList(),
) {
    val chosen get() = choices.find { it.rootId == rootId }

    fun problem(isAdmin: Boolean) =
        when {
            chosen == null && isAdmin -> "Downloads need a folder to go to. Turn on “Shelfmark may add files here” for an audiobook folder."
            chosen == null -> "Downloads need a folder to go to. Ask an admin to set one up."
            chosen?.available == true -> null
            isAdmin -> "The server can't use this folder, so downloads will fail. Choose the right folder in the audiobook folders."
            else -> "The server can't use this folder, so downloads will fail. Ask an admin to choose the right folder."
        }
}

@Serializable
data class SignIn(
    internal val id: String,
    val url: String,
    private val landing: String,
) {
    internal fun isFor(market: Market) =
        url.startsWith("https://www.${market.site.replace("audible", "amazon")}/") && landing.startsWith("https://www.${market.site}/")

    fun isDone(address: String): Boolean {
        val (here, there) = listOf(address, landing).map { runCatching { Url(it) }.getOrNull() ?: return false }
        return here.protocol == there.protocol &&
            here.host == there.host &&
            here.port == there.port &&
            here.encodedPath == there.encodedPath
    }
}

@Serializable
private data class Synced(
    val accounts: Int = 0,
    val titles: Long = 0,
    val added: Long = 0,
    val removed: Long = 0,
    val failed: List<Failure> = emptyList(),
) {
    @Serializable
    data class Failure(
        val name: String,
        val message: String,
    )

    val text: String
        get() {
            val news =
                listOf(added to "new", removed to "removed").filter { it.first > 0 }.map { (number, what) ->
                    "${grouped(number)} $what"
                }
            val found = (listOf(count(titles, "title")) + news).joinToString()
            return (listOfNotNull(found.takeIf { accounts > 0 }) + failed.map { "${it.name}: ${it.message}" }).joinToString("\n")
        }
}

@Serializable
private data class Added(
    val done: Long = 0,
    val failed: List<Failure> = emptyList(),
) {
    @Serializable
    data class Failure(
        val audiobookId: Long,
        val title: String,
        val message: String,
    )

    val text get() =
        listOfNotNull(
            "${count(done, "audiobook")} added to your library".takeIf { done > 0 },
            "${count(failed.size.toLong(), "audiobook")} could not be added".takeIf { failed.isNotEmpty() },
        ).joinToString("\n").ifEmpty { "Cancelled" }
}

class Audible internal constructor(
    private val country: String,
    private val scope: CoroutineScope,
    private val reach: suspend (suspend (Server) -> Unit) -> Refused?,
    private val refresh: suspend () -> Unit,
) {
    private val known = MutableStateFlow<AudibleStatus?>(null)
    private val target = MutableStateFlow<AudibleFolders?>(null)
    private val login = MutableStateFlow<SignIn?>(null)
    private val queue = MutableStateFlow(emptyList<Long>())
    private val failures = MutableStateFlow(emptyMap<Long, String>())
    private val sending = Mutex()
    private var sent = emptyList<Long>()

    val status: StateFlow<AudibleStatus?> = known.asStateFlow()
    val folders: StateFlow<AudibleFolders?> = target.asStateFlow()
    val signInPage: StateFlow<SignIn?> = login.asStateFlow()
    val waiting: StateFlow<List<Long>> = queue.asStateFlow()
    val failed: StateFlow<Map<Long, String>> = failures.asStateFlow()
    val market get() = known.value?.market ?: Market.near(country)

    val syncing = Errand("audible_sync", reach, ::reading, { json.decodeFromJsonElement<Synced>(it).text }, ::renew)
    val adding = Errand("audible_download", reach, ::moving, ::added, ::arrived)

    internal fun clear() {
        scope.coroutineContext.cancelChildren()
        syncing.clear()
        adding.clear()
        known.value = null
        target.value = null
        login.value = null
        queue.value = emptyList()
        failures.value = emptyMap()
    }

    suspend fun load(): String? =
        tell {
            known.value = it.audible("audible_status")
            target.value = it.audibleFolders()
        }

    suspend fun signIn(market: Market): String? =
        tell { server ->
            val found = server.startSignIn(market)
            if (!found.isFor(market)) throw Refused(Problem.Failed, "The server gave an address that doesn't belong to Amazon.")
            login.value = found
        }

    suspend fun finish(address: String): String? {
        val current = login.value ?: return null
        login.value = null
        return tell { known.value = it.finishSignIn(current.id, address) }.also { if (it == null) sync() }
    }

    suspend fun cancelSignIn() {
        val current = login.value ?: return
        login.value = null
        reach { it.cancelSignIn(current.id) }
    }

    suspend fun remove(account: AudibleAccount): String? =
        change { it.audible("audible_remove_account", "key" to JsonPrimitive(account.key)) }

    suspend fun disconnect(): String? = change { it.audible("audible_disconnect") }

    suspend fun choose(folder: AudibleFolder): String? = tell { target.value = it.setAudibleFolder(folder.rootId) }

    fun sync() {
        scope.launch { syncing.run() }
    }

    fun add(titles: List<Entry>) {
        val ids = titles.mapNotNull { it.audiobookId }
        failures.update { it - ids.toSet() }
        queue.update { (it + ids).distinct() }
        scope.launch { sending.withLock { send() } }
    }

    fun stopAdding() {
        queue.value = sent
        adding.stop()
    }

    private suspend fun send() {
        while (queue.value.isNotEmpty()) {
            sent = queue.value
            adding.run(mapOf("ids" to JsonArray(sent.map(::JsonPrimitive))))
        }
    }

    private suspend fun arrived() {
        renew()
        queue.update { it - sent.toSet() }
    }

    private fun added(result: JsonElement): String {
        val found = json.decodeFromJsonElement<Added>(result)
        failures.update { before -> before + found.failed.associate { it.audiobookId to it.message } }
        return found.text
    }

    private suspend fun renew() {
        load()
        refresh()
    }

    private suspend fun change(work: suspend (Server) -> AudibleStatus): String? =
        tell { known.value = work(it) }.also { if (it == null) refresh() }

    private suspend fun tell(work: suspend (Server) -> Unit): String? = reach(work)?.text
}

private fun reading(step: Step) =
    when (step.phase) {
        "library" -> Stage("Reading your Audible library", "${count(step.done, "title")} so far")
        "covers" -> Stage("Fetching covers", step.counted, step.part)
        else -> Stage("Starting")
    }

private fun moving(step: Step): Stage {
    val (phase, part) =
        when (step.phase) {
            "license" -> "Contacting Audible" to null
            "downloading" -> "Downloading" to step.part
            "decrypting" -> "Converting" to step.part
            else -> "Finishing up" to null
        }
    val place = if (step.items > 1) "${step.item} of ${step.items} · " else ""
    return Stage(step.current.orEmpty(), place + phase, part)
}
