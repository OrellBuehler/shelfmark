package app.shelfmark.library

import app.shelfmark.library.db.LibraryQueries
import app.shelfmark.reader.Place
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import kotlin.time.Instant
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid
import app.shelfmark.library.db.Mark as Row
import app.shelfmark.library.db.Status as Opinion

private const val OWN = ""
private const val HIGHLIGHT = "highlight"
private const val BOOKMARK = "bookmark"
private const val SHEET = "epubcfi(/6/"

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
    val annotations: List<Annotation>,
    val words: List<SentWord>,
    val audio: Boolean,
    val listened: List<SentListening>,
)

@Serializable
internal data class SentPosition(
    val book: Long,
    val format: String,
    val at: Long,
    val fraction: Double,
    val locator: Locator? = null,
    val page: Long? = null,
)

@Serializable
internal data class SentSpan(
    val id: String,
    val book: Long,
    val start: Long,
    val seconds: Long,
    val from: Double,
    val to: Double,
    val pages: Int? = null,
)

@Serializable
internal data class SentStatus(
    val book: Long,
    val status: String?,
    val at: Long,
    val rating: Int? = null,
)

@Serializable
internal data class News(
    val cursor: String,
    val more: Boolean,
    val positions: List<Position>,
    val books: List<Total> = emptyList(),
    val annotations: List<Annotation> = emptyList(),
    val statuses: List<SentStatus> = emptyList(),
    val words: List<SentWord>? = null,
    val listened: List<FoundListening>? = null,
)

@Serializable
internal data class Annotation(
    val id: String,
    val book: Long,
    val updated: Long,
    val deleted: Boolean = false,
    val kind: String = HIGHLIGHT,
    val cfi: String? = null,
    val locator: Locator? = null,
    val text: String? = null,
    val note: String? = null,
    val color: String? = null,
    val chapter: String? = null,
    val created: String? = null,
)

@Serializable
internal data class Position(
    val book: Long,
    val source: String,
    val device: String? = null,
    val at: Long,
    val fraction: Double,
    val locator: Locator? = null,
    val page: Long? = null,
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
    val text: Around? = null,
)

@Serializable
internal data class Around(
    val before: String? = null,
    val highlight: String? = null,
    val after: String? = null,
) {
    fun start() = if (before?.lastOrNull()?.isLetter() == true) highlight?.substringAfter(' ') else highlight
}

@Serializable
internal data class Locations(
    val progression: Double,
    val totalProgression: Double? = null,
)

private fun String.page() =
    if (startsWith(SHEET)) {
        removePrefix(SHEET)
            .takeWhile { it.isDigit() }
            .toLongOrNull()
            ?.div(2)
    } else {
        null
    }

internal class Journal(
    private val table: LibraryQueries,
    private val sheet: (Long) -> String?,
) {
    private val newest = MutableStateFlow(emptyMap<Long, Spot>())
    private val measured = MutableStateFlow(emptyMap<Long, Pace>())
    val spots: StateFlow<Map<Long, Spot>> = newest.asStateFlow()
    val paces: StateFlow<Map<Long, Pace>> = measured.asStateFlow()
    private val marked = MutableStateFlow(emptyMap<Long, List<Marking>>())
    val marks: StateFlow<Map<Long, List<Marking>>> = marked.asStateFlow()

    fun load() {
        loadMarks()
        measured.value = table.paces().executeAsList().associate { it.entry to Pace(it.seconds, it.fraction, it.pages?.toInt()) }
        newest.value =
            table.places().executeAsList().groupBy { it.entry }.mapValues { (_, places) ->
                val last = places.maxBy { it.at }
                val own = places.find { it.source == OWN }

                fun place(at: app.shelfmark.library.db.Place) = Place(at.href, at.progression, at.total)
                if (last == own) Spot(place(last), last.at) else Spot(place(last), last.at, last.device, own?.let(::place))
            }
    }

    private fun loadMarks() {
        marked.value =
            table
                .marks()
                .executeAsList()
                .map { row ->
                    Marking(
                        id = row.id,
                        book = row.entry,
                        place = row.href?.let { Place(it, row.progression, row.total) },
                        before = row.before,
                        text = row.text,
                        after = row.after,
                        ink = row.color?.let(Ink::of),
                        note = row.note,
                        chapter = row.chapter,
                        created = row.created,
                    )
                }.sortedWith(compareBy({ it.place?.totalProgression ?: 1.0 }, { it.created }))
                .groupBy { it.book }
    }

    fun add(
        id: String,
        book: Long,
        quote: Quote,
        ink: Ink?,
        at: Long,
    ) {
        val created = Instant.fromEpochMilliseconds(at).toString()
        val place = quote.place
        table.setMark(
            Row(
                id = id,
                entry = book,
                href = place.href,
                progression = place.progression,
                total = place.totalProgression,
                before = quote.before,
                text = quote.text,
                after = quote.after,
                color = ink?.sent,
                note = null,
                chapter = quote.chapter,
                created = created,
                updated = at,
                own = 1,
                gone = 0,
                waiting = 1,
            ),
        )
        loadMarks()
    }

    fun change(
        mark: Marking,
        gone: Boolean,
        at: Long,
    ) {
        val row = table.mark(mark.id).executeAsOneOrNull() ?: return
        table.setMark(
            row.copy(
                color = mark.ink?.sent,
                note = mark.note?.trim()?.ifEmpty { null },
                updated = maxOf(at, row.updated + 1),
                gone = if (gone) 1 else 0,
                waiting = 1,
            ),
        )
        loadMarks()
    }

    fun annotations() =
        table.waitingMarks().executeAsList().map { row ->
            if (row.gone == 1L) return@map Annotation(row.id, row.entry, row.updated, deleted = true)
            val around = Around(row.before, row.text, row.after)
            val own = row.href?.takeIf { row.own == 1L }
            val page = own?.toLongOrNull()
            Annotation(
                id = row.id,
                book = row.entry,
                updated = row.updated,
                kind = if (row.color == null) BOOKMARK else HIGHLIGHT,
                cfi = page?.let { "$SHEET${2 * it})" },
                locator = own?.takeIf { page == null }?.let { Locator(it, Locations(row.progression, row.total), around) },
                text = row.text,
                note = row.note,
                color = row.color,
                chapter = row.chapter,
                created = row.created,
            )
        }

    private fun keep(found: Annotation) {
        if (table.mark(found.id).executeAsOneOrNull()?.waiting == 1L) return
        if (found.deleted) return table.removeMark(found.id).let {}
        val at = found.locator
        val page = found.cfi?.takeIf { at == null && sheet(found.book) != null }?.page()
        val pages = measured.value[found.book]?.pages
        table.setMark(
            Row(
                id = found.id,
                entry = found.book,
                href = at?.href ?: page?.toString(),
                progression = at?.locations?.progression ?: 0.0,
                total = at?.locations?.totalProgression ?: if (page != null && pages != null) page.toDouble() / pages else 1.0,
                before = at?.text?.before.orEmpty(),
                text = found.text ?: at?.text?.start().orEmpty(),
                after = at?.text?.after.orEmpty(),
                color = if (found.kind == BOOKMARK) null else Ink.of(found.color).sent,
                note = found.note,
                chapter = found.chapter,
                created = found.created.orEmpty(),
                updated = found.updated,
                own = 0,
                gone = 0,
                waiting = 0,
            ),
        )
    }

    fun rate(
        entry: Entry,
        status: String?,
        rating: Int?,
        at: Long,
    ) {
        val before = table.status(entry.id).executeAsOneOrNull()
        val latest = maxOf(at, before?.let { it.at + 1 } ?: at)
        table.setStatus(Opinion(entry.id, status, rating?.toLong() ?: before?.rating, latest, 1))
    }

    fun rated(entries: List<Entry>): List<Entry> {
        val opinions = table.statuses().executeAsList().associateBy { it.entry }
        return entries.map { entry ->
            val opinion = opinions[entry.id] ?: return@map entry
            entry.copy(
                status = opinion.status,
                myRating =
                    opinion.rating?.toInt()?.takeIf { it > 0 } ?: entry.myRating.takeIf { opinion.rating == null },
            )
        }
    }

    fun statuses() =
        table
            .statuses()
            .executeAsList()
            .filter { it.waiting == 1L }
            .map { SentStatus(it.entry, it.status, it.at, it.rating?.toInt()) }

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

    fun measure(
        id: Long,
        pages: Int,
    ) {
        val pace = (measured.value[id] ?: Pace()).copy(pages = pages)
        table.setPace(id, pace.seconds, pace.fraction, pages.toLong())
        measured.update { it + (id to pace) }
    }

    fun positions() =
        table.waitingPlaces().executeAsList().map {
            val page = it.href.toLongOrNull()
            if (page == null) {
                SentPosition(it.entry, EPUB, it.at, it.total, Locator(it.href, Locations(it.progression, it.total)))
            } else {
                SentPosition(it.entry, sheet(it.entry) ?: PDF, it.at, it.total, page = page)
            }
        }

    fun spans() =
        table.spans().executeAsList().map {
            val pages = measured.value[it.entry]?.pages?.takeIf { _ -> sheet(it.entry) != null }
            SentSpan(it.id, it.entry, it.start, it.seconds, it.first, it.last, pages)
        }

    fun keep(
        sent: Sent,
        news: News,
    ) {
        table.transaction {
            sent.positions.forEach { table.placeSent(it.book, OWN, it.at) }
            sent.spans.forEach { table.removeSpan(it.id) }
            sent.annotations.forEach { table.markSent(it.id, it.updated) }
            table.removeGoneMarks()
            sent.statuses.forEach { table.statusSent(it.book, it.at) }
            news.statuses.forEach { found ->
                if (table.status(found.book).executeAsOneOrNull()?.waiting != 1L) {
                    table.setStatus(Opinion(found.book, found.status, found.rating?.toLong() ?: 0, found.at, 0))
                }
            }
            news.annotations.forEach(::keep)
            news.positions.forEach { found ->
                val at = found.locator
                val page = found.page?.takeIf { sheet(found.book) != null }
                val href = at?.href ?: page?.toString() ?: return@forEach
                val device = found.device ?: "another device"
                table.setPlace(found.book, found.source, device, href, at?.locations?.progression ?: 0.0, found.fraction, found.at, 0)
            }
            news.books.forEach { found ->
                val pace = measured.value[found.book]?.takeIf { it.seconds > found.seconds } ?: Pace(found.seconds, found.fraction)
                val pages = measured.value[found.book]?.pages?.takeIf { sheet(found.book) != null }
                table.setPace(found.book, pace.seconds, pace.fraction, pages?.toLong() ?: found.pages)
            }
        }
        load()
    }

    fun clear() {
        table.removePlaces()
        table.removeSpans()
        table.removePaces()
        table.removeMarks()
        table.removeStatuses()
        newest.value = emptyMap()
        measured.value = emptyMap()
        marked.value = emptyMap()
    }
}
