package app.shelfmark.library

import app.shelfmark.library.db.LibraryQueries
import app.shelfmark.reader.Place
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

private const val OWN = ""

@Serializable
internal data class Device(
    val id: String,
    val name: String,
)

@Serializable
internal data class Sent(
    val device: Device,
    val sentAt: Long,
    val cursor: String?,
    val positions: List<SentPosition>,
    val spans: List<SentSpan>,
    val statuses: List<SentStatus>,
    val books: List<Long>,
)

@Serializable
internal data class SentPosition(
    val book: Long,
    val format: String,
    val at: Long,
    val fraction: Double,
    val locator: Locator,
)

@Serializable
internal data class SentSpan(
    val id: String,
    val book: Long,
    val start: Long,
    val seconds: Long,
    val from: Double,
    val to: Double,
)

@Serializable
internal data class SentStatus(
    val book: Long,
    val status: String,
    val at: Long,
)

@Serializable
internal data class News(
    val cursor: String,
    val more: Boolean,
    val positions: List<Position>,
    val books: List<Total> = emptyList(),
)

@Serializable
internal data class Position(
    val book: Long,
    val source: String,
    val device: String? = null,
    val at: Long,
    val fraction: Double,
    val locator: Locator? = null,
)

@Serializable
internal data class Total(
    val book: Long,
    val pages: Long,
    val seconds: Double,
    val fraction: Double,
)

@Serializable
internal data class Locator(
    val href: String,
    val locations: Locations,
)

@Serializable
internal data class Locations(
    val progression: Double,
    val totalProgression: Double? = null,
)

internal class Journal(
    private val table: LibraryQueries,
) {
    private val newest = MutableStateFlow(emptyMap<Long, Spot>())
    private val measured = MutableStateFlow(emptyMap<Long, Pace>())
    val spots: StateFlow<Map<Long, Spot>> = newest.asStateFlow()
    val paces: StateFlow<Map<Long, Pace>> = measured.asStateFlow()

    fun load() {
        measured.value = table.paces().executeAsList().associate { it.entry to Pace(it.seconds, it.fraction, it.pages?.toInt()) }
        newest.value =
            table.places().executeAsList().groupBy { it.entry }.mapValues { (_, places) ->
                val last = places.maxBy { it.at }
                val own = places.find { it.source == OWN }

                fun place(at: app.shelfmark.library.db.Place) = Place(at.href, at.progression, at.total)
                if (last == own) Spot(place(last), last.at) else Spot(place(last), last.at, last.device, own?.let(::place))
            }
    }

    fun save(
        id: Long,
        place: Place,
        at: Long,
    ) {
        val latest = maxOf(at, newest.value[id]?.let { it.at + 1 } ?: at)
        table.setPlace(id, OWN, "", place.href, place.progression, place.totalProgression, latest, 1)
        load()
    }

    @OptIn(ExperimentalUuidApi::class)
    fun save(
        id: Long,
        read: Read,
    ) {
        table.addSpan(Uuid.random().toHexString(), id, read.start, read.seconds, read.from, read.to)
        if (read.to <= read.from) return
        val before = measured.value[id] ?: Pace()
        val pace = before.copy(seconds = before.seconds + read.seconds, fraction = before.fraction + read.to - read.from)
        table.setPace(id, pace.seconds, pace.fraction, pace.pages?.toLong())
        measured.update { it + (id to pace) }
    }

    fun positions() =
        table.waitingPlaces().executeAsList().map {
            SentPosition(it.entry, EPUB, it.at, it.total, Locator(it.href, Locations(it.progression, it.total)))
        }

    fun spans() = table.spans().executeAsList().map { SentSpan(it.id, it.entry, it.start, it.seconds, it.first, it.last) }

    fun keep(
        sent: Sent,
        news: News,
    ) {
        table.transaction {
            sent.positions.forEach { table.placeSent(it.book, OWN, it.at) }
            sent.spans.forEach { table.removeSpan(it.id) }
            news.positions.forEach { found ->
                val at = found.locator ?: return@forEach
                val device = found.device ?: "another device"
                table.setPlace(found.book, found.source, device, at.href, at.locations.progression, found.fraction, found.at, 0)
            }
            news.books.forEach { found ->
                val pace = measured.value[found.book]?.takeIf { it.seconds > found.seconds } ?: Pace(found.seconds, found.fraction)
                table.setPace(found.book, pace.seconds, pace.fraction, found.pages)
            }
        }
        load()
    }

    fun clear() {
        table.removePlaces()
        table.removeSpans()
        table.removePaces()
        newest.value = emptyMap()
        measured.value = emptyMap()
    }
}
