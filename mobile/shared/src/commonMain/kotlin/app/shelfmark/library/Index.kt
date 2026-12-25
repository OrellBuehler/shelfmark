package app.shelfmark.library

enum class Order { Added, Title, Author, Series }

data class Filter(
    val search: String = "",
    val order: Order = Order.Added,
    val downloaded: Boolean = false,
)

internal expect fun String.folded(): String

internal class Index(
    entries: List<Entry>,
) {
    private val rows = entries.map(::Row)

    fun find(filter: Filter): List<Entry> {
        val words =
            filter.search
                .folded()
                .split(' ')
                .filter { it.isNotEmpty() }
        return rows
            .filter { row -> (!filter.downloaded || row.entry.file != null) && words.all { it in row.text } }
            .sortedWith(orders.getValue(filter.order))
            .map { it.entry }
    }

    private class Row(
        val entry: Entry,
    ) {
        val title = entry.sort.folded()
        val author = entry.authorSort.folded()
        val series = entry.series?.folded()
        val text = (listOf(entry.title) + entry.authors + listOfNotNull(entry.series) + entry.tags).joinToString("\n").folded()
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
