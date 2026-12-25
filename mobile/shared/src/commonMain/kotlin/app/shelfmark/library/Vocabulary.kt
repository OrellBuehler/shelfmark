package app.shelfmark.library

import app.shelfmark.library.db.LibraryQueries
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.Serializable
import app.shelfmark.library.db.Word as Row

private const val LONGEST = 60
private const val MOST = 3
private const val AROUND = 200
private const val SOON = 10 * 60_000L
private const val DAY = 86_400_000L
private val pauses = listOf(1, 3, 7, 16, 35, 90)

data class Vocable(
    val word: String,
    val book: Long?,
    val before: String,
    val after: String,
    val looked: Long,
    val streak: Int,
    val due: Long,
) {
    val around get() =
        Snippet(
            if (before.lastOrNull()?.isLetterOrDigit() == true) "$before " else before,
            word,
            if (after.firstOrNull()?.isLetterOrDigit() == true) " $after" else after,
        )
}

@Serializable
internal data class SentWord(
    val word: String,
    val book: Long? = null,
    val before: String = "",
    val after: String = "",
    val looked: Long = 0,
    val streak: Int = 0,
    val due: Long = 0,
    val updated: Long,
    val deleted: Boolean = false,
)

internal class Vocabulary(
    private val table: LibraryQueries,
) {
    private val found = MutableStateFlow(emptyList<Vocable>())
    val words: StateFlow<List<Vocable>> = found.asStateFlow()

    fun load() {
        found.value =
            table.words().executeAsList().map {
                Vocable(it.word, it.entry, it.before, it.after, it.looked, it.streak.toInt(), it.due)
            }
    }

    fun add(
        book: Long,
        quote: Quote,
        at: Long,
    ) {
        val word = quote.text.term() ?: return
        val before = table.word(word).executeAsOneOrNull()
        val start = (quote.before + quote.text.takeWhile { !it.isLetterOrDigit() }).takeLast(AROUND)
        val end = (quote.text.takeLastWhile { !it.isLetterOrDigit() } + quote.after).take(AROUND)
        table.setWord(Row(word, book, start, end, at, 0, at, later(at, before), 0, 1))
        load()
    }

    fun answer(
        word: Vocable,
        known: Boolean,
        at: Long,
    ) {
        val row = table.word(word.word).executeAsOneOrNull() ?: return
        val streak = if (known) row.streak + 1 else 0
        val pause = if (known) pauses[minOf(row.streak.toInt(), pauses.lastIndex)] * DAY else SOON
        table.setWord(row.copy(streak = streak, due = at + pause, updated = later(at, row), waiting = 1))
        load()
    }

    fun remove(
        word: Vocable,
        at: Long,
    ) {
        val row = table.word(word.word).executeAsOneOrNull() ?: return
        table.setWord(row.copy(updated = later(at, row), gone = 1, waiting = 1))
        load()
    }

    private fun later(
        at: Long,
        row: Row?,
    ) = maxOf(at, row?.let { it.updated + 1 } ?: at)

    fun waiting() =
        table.waitingWords().executeAsList().map {
            SentWord(it.word, it.entry, it.before, it.after, it.looked, it.streak.toInt(), it.due, it.updated, it.gone == 1L)
        }

    fun keep(
        sent: List<SentWord>,
        news: List<SentWord>?,
    ) {
        if (news == null) return
        sent.forEach { table.wordSent(it.word, it.updated) }
        table.removeGoneWords()
        for (one in news) {
            if (table.word(one.word).executeAsOneOrNull()?.waiting == 1L) continue
            if (one.deleted) {
                table.removeWord(one.word)
            } else {
                table.setWord(
                    Row(one.word, one.book, one.before, one.after, one.looked, one.streak.toLong(), one.due, one.updated, 0, 0),
                )
            }
        }
        load()
    }

    fun clear() {
        table.removeWords()
        found.value = emptyList()
    }
}

internal fun String.term(): String? =
    trim { !it.isLetterOrDigit() }
        .split(Regex("""\s+"""))
        .takeIf { it.size <= MOST }
        ?.joinToString(" ")
        ?.takeIf { word -> word.length <= LONGEST && word.any { it.isLetter() } }

fun List<Vocable>.due(at: Long): List<Vocable> = filter { it.due <= at }.sortedBy { it.due }
