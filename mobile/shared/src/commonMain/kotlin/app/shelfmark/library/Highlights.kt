package app.shelfmark.library

private const val OLD = 30L

data class Marked(
    val entry: Entry,
    val marks: List<Marking>,
) {
    private val texts by lazy {
        marks.map { (listOfNotNull(it.text, it.note, it.chapter, entry.title) + entry.authors).joinToString(" ").folded() }
    }

    internal fun matching(words: List<String>) =
        copy(marks = marks.filterIndexed { at, _ -> texts[at].let { text -> words.all { it in text } } })
}

fun List<Marked>.matching(search: String): List<Marked> {
    val words = search.words()
    return if (words.isEmpty()) this else map { it.matching(words) }.filter { it.marks.isNotEmpty() }
}

fun counted(books: List<Marked>) =
    "${count(books.sumOf { it.marks.size }.toLong(), "highlight")} from ${count(books.size.toLong(), "book")}"

internal fun highlights(
    entries: List<Entry>,
    marks: Map<Long, List<Marking>>,
): List<Marked> =
    entries
        .filter { it.id > 0 }
        .mapNotNull { entry ->
            marks[entry.id]
                ?.filter { !it.isBookmark || !it.note.isNullOrBlank() }
                ?.takeIf { it.isNotEmpty() }
                ?.let { Marked(entry, it) }
        }.sortedByDescending { book -> book.marks.maxOf { it.created } }

internal fun List<Marking>.ofTheDay(today: Long): Marking? {
    val quotes = filter { !it.isBookmark && it.text.isNotBlank() }
    return listOf(OLD, 1).firstNotNullOfOrNull { age ->
        val last = date(today - age)
        val old = quotes.filter { it.created.take(last.length) <= last }.sortedWith(compareBy({ hash(it.id) }, { it.id }))
        old.getOrNull(if (old.isEmpty()) 0 else today.mod(old.size))
    }
}

private fun hash(text: String) =
    text.encodeToByteArray().fold(0xcbf29ce484222325u) { hash, byte -> (hash xor byte.toUByte().toULong()) * 0x100000001b3u }
