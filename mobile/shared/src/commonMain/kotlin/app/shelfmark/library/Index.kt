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
)

data class Filter(
    val search: String = "",
    val order: Order = Order.Added,
    val downloaded: Boolean = false,
    val pick: Pick? = null,
    val audio: Boolean = false,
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
            Status.entries.map { status -> Choice(Pick(Kind.Status, status.label), rows.count { it.entry.state == status }) }

    fun find(
        filter: Filter,
        searches: List<Search> = emptyList(),
    ): List<Entry>? {
        val words = filter.search.words()
        val pick = filter.pick
        val fits: (Entry) -> Boolean =
            when (pick?.kind) {
                null -> { _ -> true }
                Kind.Authors -> { entry -> pick.name in entry.authors }
                Kind.Series -> { entry -> pick.name == entry.series }
                Kind.Tags -> { entry -> pick.name in entry.tags }
                Kind.Status -> { entry -> pick.name == entry.state?.label }
                Kind.Saved -> searches.find { it.name == pick.name }?.books?.let { books -> { entry -> entry.id in books } } ?: return null
            }
        return rows
            .filter { (entry) -> !filter.downloaded || entry.file != null || entry.audioSaved }
            .filter { (entry) -> !filter.audio || entry.playable }
            .filter { row -> fits(row.entry) && words.all { it in row.text } }
            .sortedWith(orders.getValue(if (pick?.kind == Kind.Series) Order.Series else filter.order))
            .map { it.entry }
    }

    private fun choices(
        kind: Kind,
        names: (Entry) -> List<Pair<String, String>>,
    ) = rows
        .flatMap { names(it.entry) }
        .groupBy({ it.first }, { it.second.folded() })
        .toList()
        .sortedBy { (_, sorts) -> sorts.first() }
        .map { (name, sorts) -> Choice(Pick(kind, name), sorts.size) }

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
        val orders =
            mapOf(
                Order.Added to compareByDescending<Row> { it.entry.timestamp }.thenBy { it.title },
                Order.Title to compareBy { it.title },
                Order.Author to compareBy({ it.author }, { it.series.orEmpty() }, { it.entry.seriesIndex }, { it.title }),
                Order.Series to compareBy({ it.series == null }, { it.series }, { it.entry.seriesIndex }, { it.title }),
            )
    }
}
