package app.shelfmark.library

import kotlinx.serialization.Serializable

private const val ENOUGH = 5
private const val LARGE = 300_000_000L
private const val DAY = 86_400_000L

@Serializable
data class Offline(
    val on: Boolean = true,
    internal val fetched: Set<Long> = emptySet(),
    internal val dropped: Set<Long> = emptySet(),
) {
    internal fun missing(
        entries: List<Entry>,
        started: List<Started>,
    ): List<Entry> {
        val open = started.filter { !it.listens }.map { it.entry } + entries.filter { it.state == Status.Reading }
        val reading = open.distinctBy { it.id }.take(ENOUGH)
        return (reading + reading.mapNotNull { next(it, entries) })
            .distinctBy { it.id }
            .filter { it.readable && it.file == null && it.size <= LARGE && it.id !in dropped }
    }

    private fun next(
        entry: Entry,
        entries: List<Entry>,
    ) = entries
        .filter { entry.series != null && it.series == entry.series && it.seriesIndex > entry.seriesIndex && it.state != Status.Read }
        .minByOrNull { it.seriesIndex }

    internal fun finished(
        entries: List<Entry>,
        spots: Map<Long, Spot>,
        now: Long,
    ) = entries.filter { it.id in fetched && it.file != null && it.state == Status.Read && now - (spots[it.id]?.at ?: 0) > DAY }

    internal fun fetch(id: Long) = copy(fetched = fetched + id)

    internal fun ask(id: Long) = copy(fetched = fetched - id, dropped = dropped - id)

    internal fun drop(id: Long) = copy(fetched = fetched - id, dropped = dropped + id)
}

data class Saved(
    val entry: Entry,
    val size: Long,
    val listens: Boolean = false,
) {
    val id get() = if (listens) entry.audioKey else entry.id
}
