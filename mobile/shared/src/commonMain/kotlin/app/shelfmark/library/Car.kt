package app.shelfmark.library

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.coroutines.CoroutineContext

private const val PATIENCE = 10_000L

enum class CarTab(
    val label: String,
) {
    Started("Continue"),
    All("Audiobooks"),
    Authors("Authors"),
    Saved("Downloaded"),
}

data class Ride(
    val entry: Entry,
    val fraction: Double = 0.0,
) {
    val letter get() =
        entry.sort
            .folded()
            .firstOrNull { it.isLetterOrDigit() }
            ?.takeIf { it.isLetter() }
            ?.uppercase() ?: "#"
    val text: String
        get() {
            val seconds = ((entry.audio?.durationMs ?: 0) * (1 - fraction) / 1000).toLong()
            val length = duration(seconds).takeIf { seconds > 0 }?.let { if (fraction > 0) "$it left" else it }
            return listOfNotNull(entry.byline.ifEmpty { null }, length).joinToString(" · ")
        }
}

data class CarAuthor(
    val name: String,
    val rides: List<Ride>,
) {
    val text get() = count(rides.size.toLong(), "audiobook")
}

class CarLibrary internal constructor(
    entries: List<Entry>,
    private val heard: Map<Long, Heard>,
) {
    private val index = Index(entries.filter { it.playable })
    val all = rides(Filter(order = Order.Title))
    val started = started(all.map { it.entry }, emptyMap(), heard).map { Ride(it.entry, it.fraction) }
    val saved = all.filter { it.entry.audioSaved }
    val authors: List<CarAuthor> by lazy {
        val books =
            rides(Filter(order = Order.Author))
                .flatMap { ride ->
                    ride.entry.authors.map { it to ride }
                }.groupBy({ it.first }, { it.second })
        index.choices.filter { it.pick.kind == Kind.Authors }.map { CarAuthor(it.pick.name, books[it.pick.name].orEmpty()) }
    }
    val tabs =
        CarTab.entries.filter {
            rides(it).isNotEmpty() ||
                it == CarTab.Authors &&
                all.any { ride ->
                    ride.entry.authors.isNotEmpty()
                }
        }

    fun rides(tab: CarTab): List<Ride> =
        when (tab) {
            CarTab.Started -> started
            CarTab.All -> all
            CarTab.Authors -> emptyList()
            CarTab.Saved -> saved
        }

    fun find(spoken: String): List<Ride> {
        val said = spoken.spokenWords()
        val rides = (started + all).distinctBy { it.entry.id }
        return rides
            .map { ride -> ride to ride.words().let { words -> said.count { word -> words.any { it.startsWith(word) } } } }
            .filter { (_, hits) -> hits * 2 >= said.size }
            .sortedByDescending { (_, hits) -> hits }
            .map { (ride, _) -> ride }
    }

    private fun rides(filter: Filter) = index.find(filter).orEmpty().map { Ride(it, fraction(it)) }

    private fun fraction(entry: Entry) = if (entry.state == Status.Read) 1.0 else heard[entry.audiobookId]?.fraction ?: 0.0

    private fun Ride.words() =
        (listOf(entry.title) + entry.authors + entry.audio?.narrators.orEmpty() + listOfNotNull(entry.series)).flatMap { it.spokenWords() }

    private fun String.spokenWords() = folded().map { if (it.isLetterOrDigit()) it else ' ' }.joinToString("").words()
}

class Car internal constructor(
    private val account: StateFlow<Account?>,
    private val entries: StateFlow<List<Entry>?>,
    private val heard: StateFlow<Map<Long, Heard>>,
    private val work: CoroutineContext = Dispatchers.Default,
) {
    val changes: Flow<CarLibrary?> =
        combine(
            account.map { it == null }.distinctUntilChanged(),
            entries,
            heard.map { all -> all.entries.sortedByDescending { it.value.at }.map { it.key } }.distinctUntilChanged(),
        ) { _, _, _ -> now() }.conflate().flowOn(work)

    suspend fun load(): CarLibrary? {
        if (account.value == null) return null
        withTimeoutOrNull(PATIENCE) { entries.filterNotNull().first() }
        return withContext(work) { now() }
    }

    private fun now() = entries.value?.let { CarLibrary(it, heard.value) }
}
