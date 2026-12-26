package app.shelfmark.library

private const val MOST = 12

enum class Lane(
    val label: String,
    val all: Filter?,
) {
    Next("Next in your series", null),
    Want("Want to read", Filter(status = Status.Want)),
    Added("Recently added", Filter()),
    Audio("Audiobooks", Filter(scope = Scope.Audiobooks)),
}

data class Lined(
    val lane: Lane,
    val books: List<Entry>,
)

internal fun lanes(
    entries: List<Entry>,
    started: List<Started>,
): List<Lined> {
    val begun = started.mapTo(mutableSetOf()) { it.entry.id }
    val latest = entries.sortedWith(compareByDescending<Entry> { it.timestamp }.thenBy { it.sort.folded() })
    val waiting = latest.filter { it.state != Status.Read && it.state != Status.Reading && it.id !in begun }
    return listOf(
        Lined(Lane.Next, next(entries, started, waiting)),
        Lined(Lane.Want, waiting.filter { it.state == Status.Want }),
        Lined(Lane.Added, latest),
        Lined(Lane.Audio, waiting.filter { it.playable }),
    ).filter { it.books.isNotEmpty() }.map { it.copy(books = it.books.take(MOST)) }
}

private fun next(
    entries: List<Entry>,
    started: List<Started>,
    waiting: List<Entry>,
): List<Entry> {
    val touched = started.map { it.entry } + entries.filter { it.state == Status.Reading || it.state == Status.Read }
    return touched
        .filter { it.series != null }
        .groupBy { it.series }
        .mapNotNull { (series, read) ->
            val last = read.maxOf { it.seriesIndex }
            waiting.filter { it.series == series && it.seriesIndex > last }.minByOrNull { it.seriesIndex }
        }
}
