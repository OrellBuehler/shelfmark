package app.shelfmark.library

import kotlinx.serialization.Serializable

enum class Order { Added, Title, Author, Series }

enum class Kind { Authors, Series, Tags, Status, Saved }

data class Pick(
    val kind: Kind,
    val name: String,
)

data class Choice(
    val pick: Pick,
    val count: Int? = null,
    val read: Int = 0,
    val books: List<Entry> = emptyList(),
) {
    val text get() = listOfNotNull(count?.let { count(it.toLong(), "book") }, "$read read".takeIf { read > 0 }).joinToString(" · ")
}

enum class Scope(
    val label: String,
) {
    All("All"),
    Books("Ebooks"),
    Audiobooks("Audiobooks"),
    ;

    internal fun has(entry: Entry) =
        when (this) {
            All -> true
            Books -> !entry.isAudiobook
            Audiobooks -> entry.playable
        }

    fun has(tip: Tip) = this == All || tip.isAudiobook == (this == Audiobooks)
}

data class Filter(
    val search: String = "",
    val order: Order = Order.Added,
    val downloaded: Boolean = false,
    val pick: Pick? = null,
    val scope: Scope = Scope.All,
    val status: Status? = null,
) {
    val narrows get() = this != Filter(order = order)
}

@Serializable
internal data class Search(
    val name: String,
    val query: String,
    val books: Set<Long>? = null,
)

internal expect fun String.folded(): String

internal fun String.words() = folded().split(' ').filter { it.isNotEmpty() }

fun List<Entry>.matching(search: String) = Index(this).find(Filter(search, Order.Title)).orEmpty()

internal class Index(
    entries: List<Entry>,
) {
    private val rows = entries.map(::Row)

    val choices =
        choices(Kind.Authors) { it.authors.zip(it.authorSorts) } +
            choices(Kind.Series) { entry -> listOfNotNull(entry.series?.let { it to it }) } +
            choices(Kind.Tags) { entry -> entry.tags.map { it to it } } +
            Status.entries.map { status ->
                val books = rows.map { it.entry }.filter { it.state == status }
                Choice(Pick(Kind.Status, status.label), books.size, books = books.take(STACK))
            }

    fun find(
        filter: Filter,
        searches: List<Search> = emptyList(),
    ): List<Entry>? {
        val words = filter.search.words()
        val pick = filter.pick
        val saved =
            when (pick?.kind) {
                Kind.Saved -> (searches.find { it.name == pick.name } ?: return emptyList()).books ?: return null
                else -> emptySet()
            }
        val fits: (Entry) -> Boolean =
            when (pick?.kind) {
                null -> { _ -> true }
                Kind.Authors -> { entry -> pick.name in entry.authors }
                Kind.Series -> { entry -> pick.name == entry.series }
                Kind.Tags -> { entry -> pick.name in entry.tags }
                Kind.Status -> { entry -> pick.name == entry.state?.label }
                Kind.Saved -> { entry -> entry.id in saved }
            }
        return rows
            .filter { (entry) -> !filter.downloaded || entry.file != null || entry.audioSaved }
            .filter { (entry) -> filter.scope.has(entry) && (filter.status == null || entry.state == filter.status) }
            .filter { row -> fits(row.entry) && words.all { it in row.text } }
            .sortedWith(orders.getValue(if (pick?.kind == Kind.Series) Order.Series else filter.order))
            .map { it.entry }
    }

    private fun choices(
        kind: Kind,
        names: (Entry) -> List<Pair<String, String>>,
    ) = rows
        .flatMap { row -> names(row.entry).map { (name, sort) -> Triple(name, sort.folded(), row.entry) } }
        .groupBy { it.first }
        .toList()
        .sortedBy { (_, found) -> found.first().second }
        .map { (name, found) ->
            val books = found.map { it.third }.sortedBy { it.seriesIndex }
            Choice(Pick(kind, name), books.size, books.count { it.state == Status.Read }, books.take(STACK))
        }

    private class Row(
        val entry: Entry,
    ) {
        val title = entry.sort.folded()
        val author = entry.authorSort.folded()
        val series = entry.series?.folded()
        val text =
            (listOf(entry.title) + entry.authors + entry.audio?.narrators.orEmpty() + listOfNotNull(entry.series) + entry.tags)
                .joinToString("\n")
                .folded()

        operator fun component1() = entry
    }

    private companion object {
        const val STACK = 3
        val orders =
            mapOf(
                Order.Added to compareByDescending<Row> { it.entry.timestamp }.thenBy { it.title },
                Order.Title to compareBy { it.title },
                Order.Author to compareBy({ it.author }, { it.series.orEmpty() }, { it.entry.seriesIndex }, { it.title }),
                Order.Series to compareBy({ it.series == null }, { it.series }, { it.entry.seriesIndex }, { it.title }),
            )
    }
}
