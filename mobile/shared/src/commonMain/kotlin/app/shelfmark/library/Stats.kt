package app.shelfmark.library

import kotlinx.serialization.Serializable
import kotlin.math.roundToLong
import kotlin.time.Instant

private const val DAY = 86_400L
private const val MONTHS = 12

@Serializable
data class Stats(
    val seconds: Long,
    val pages: Long,
    val streak: Int,
    val longestStreak: Int,
    val goalStreak: Int,
    val today: Long,
    val days: List<Day>,
    val goals: Map<String, Long>,
    val progress: Achieved,
    val months: List<MonthRead>,
    val devices: List<DeviceRead>,
    val years: List<YearRead>,
    val finished: List<Finished>,
    val books: List<BookRead>,
    val listened: Long = 0,
    val audiobooks: List<AudiobookHeard> = emptyList(),
) {
    val aims get() = GoalKind.entries.map { Goal(it, goals[it.sent] ?: 0, it.done(progress)) }
    val hasDailyGoal get() = aims.any { it.kind.isDaily && it.amount > 0 }
    val totals get() =
        listOfNotNull(
            Fact("Time read", duration(seconds)),
            Fact("Time listened", duration(listened)).takeIf { listened > 0 },
            Fact("Pages", grouped(pages)),
            Fact("Current streak", count(streak.toLong(), "day")),
            Fact("Longest streak", count(longestStreak.toLong(), "day")),
            Fact("Daily goal streak", count(goalStreak.toLong(), "day")).takeIf { hasDailyGoal },
        )
    val monthsBack get() = days.firstOrNull()?.let { month(today) - month(it.day) } ?: 0

    fun sheet(back: Int): Sheet {
        val month = month(today) - back
        val first = first(month)
        val read = days.associateBy { it.day }
        val done = finished.groupBy { it.date }
        return Sheet(
            first,
            ((first + 3) % 7).toInt(),
            (first..<first(month + 1)).map { day ->
                Cell((day - first).toInt() + 1, day, read[day], done[date(day)].orEmpty(), day > today)
            },
        )
    }
}

@Serializable
data class Day(
    val day: Long,
    val seconds: Long,
    val pages: Long,
    val met: Boolean? = null,
    val listened: Long = 0,
)

@Serializable
data class Achieved(
    val today: Amount,
    val week: Amount,
    val month: Amount,
    val year: Amount,
)

@Serializable
data class Amount(
    val seconds: Long = 0,
    val pages: Long = 0,
    val days: Long = 0,
    val books: Long = 0,
)

@Serializable
data class MonthRead(
    internal val month: String,
    val seconds: Long,
    val pages: Long,
    val days: Long,
    val listened: Long = 0,
) {
    val first get() = day("$month-01")
    val total get() = seconds + listened
    val text get() = "${spent(seconds, pages, listened)}, ${count(days, "day")}"
}

@Serializable
data class DeviceRead(
    val device: String? = null,
    val seconds: Long,
    val pages: Long,
) {
    val fact get() = Fact(device ?: "Removed devices", "${duration(seconds)}, ${count(pages, "page")}")
}

@Serializable
data class YearRead(
    val year: Int,
    val seconds: Long,
    val pages: Long,
    val days: Long,
    val books: Long,
    val listened: Long = 0,
) {
    val fact get() = Fact(if (year == 0) "Unknown" else "$year", "${count(books, "book")}, ${spent(seconds, pages, listened)}")
}

@Serializable
data class Finished(
    val bookId: Long,
    val title: String? = null,
    val authors: List<String>? = null,
    internal val date: String,
) {
    val name get() = title ?: "A book no longer in the library"
    val entry get() = Entry(bookId, name, authors = authors.orEmpty())
    val day get() = day(date)
}

@Serializable
data class BookRead(
    val bookId: Long,
    val title: String,
    val seconds: Long,
    val pages: Long,
) {
    val fact get() = Fact(title, "${duration(seconds)}, ${count(pages, "page")}")
}

@Serializable
data class AudiobookHeard(
    val audiobookId: Long,
    val title: String,
    val listened: Long,
) {
    val fact get() = Fact(title, duration(listened))
}

data class Fact(
    val name: String,
    val value: String,
)

data class Sheet(
    val first: Long,
    val blanks: Int,
    val cells: List<Cell>,
) {
    val text: String
        get() {
            val read = cells.mapNotNull { it.read }
            if (read.isEmpty()) return "Nothing read"
            return "${count(read.size.toLong(), "day")}, ${spent(read.sumOf { it.seconds }, null, read.sumOf { it.listened })}"
        }
}

data class Cell(
    val number: Int,
    val day: Long,
    val read: Day?,
    val finished: List<Finished>,
    val isAhead: Boolean,
) {
    val text: String
        get() {
            val time = read?.let { spent(it.seconds, it.pages, it.listened) + if (it.met == true) ", goal reached" else "" }
            return (listOf(time ?: "Nothing read") + finished.map { "Finished: ${it.name}" }).joinToString("\n")
        }
}

enum class GoalKind(
    val label: String,
    val period: String,
    internal val sent: String,
    private val unit: Long,
    private val step: Long,
    private val first: Long,
    private val most: Long,
    internal val isDaily: Boolean = false,
) {
    Minutes("Time a day", "today", "secondsDay", 60, 5, 30, 720, true),
    Pages("Pages a day", "today", "pagesDay", 1, 5, 20, 1000, true),
    Days("Days a week", "this week", "daysWeek", 1, 1, 5, 7),
    Hours("Time a month", "this month", "secondsMonth", 3600, 1, 10, 350),
    Books("Books a year", "this year", "booksYear", 1, 1, 12, 365),
    ;

    internal fun done(progress: Achieved) =
        when (this) {
            Minutes -> progress.today.seconds
            Pages -> progress.today.pages
            Days -> progress.week.days
            Hours -> progress.month.seconds
            Books -> progress.year.books
        }

    internal fun text(amount: Long) =
        when (this) {
            Minutes, Hours -> duration(amount)
            Pages -> count(amount, "page")
            Days -> count(amount, "day")
            Books -> count(amount, "book")
        }

    internal fun more(amount: Long) = if (amount == 0L) first * unit else ((amount / unit / step + 1) * step).coerceAtMost(most) * unit

    internal fun less(amount: Long) = ((amount + unit * step - 1) / (unit * step) - 1).coerceAtLeast(0) * step * unit
}

data class Goal(
    val kind: GoalKind,
    val amount: Long,
    val done: Long,
) {
    val isSet get() = amount > 0
    val isReached get() = isSet && done >= amount
    val part get() = if (isSet) (done.toFloat() / amount).coerceAtMost(1f) else 0f
    val text get() = if (isSet) kind.text(amount) else "Off"
    val doneText get() = kind.text(done)

    fun more() = copy(amount = kind.more(amount))

    fun less() = copy(amount = kind.less(amount))
}

fun duration(seconds: Long): String {
    val minutes = (seconds / 60.0).roundToLong()
    return when {
        minutes < 60 -> "$minutes min"
        minutes % 60 == 0L -> "${grouped(minutes / 60)} h"
        minutes >= 100 * 60 -> "${grouped((minutes / 60.0).roundToLong())} h"
        else -> "${minutes / 60} h ${minutes % 60} min"
    }
}

private fun spent(
    seconds: Long,
    pages: Long?,
    listened: Long,
) = listOfNotNull(
    duration(seconds).takeIf { seconds > 0 || listened == 0L },
    pages?.takeIf { it > 0 || listened == 0L }?.let { count(it, "page") },
    "${duration(listened)} listened".takeIf { listened > 0 },
).joinToString()

internal fun count(
    number: Long,
    what: String,
) = "${grouped(number)} $what${if (number == 1L) "" else "s"}"

internal fun grouped(number: Long) =
    number
        .toString()
        .reversed()
        .chunked(3)
        .joinToString(",")
        .reversed()

private fun date(day: Long) = Instant.fromEpochSeconds(day * DAY).toString().take(10)

private fun day(date: String) = Instant.parse("${date}T00:00:00Z").epochSeconds / DAY

private fun month(day: Long) = date(day).split("-").let { (year, month) -> year.toInt() * MONTHS + month.toInt() - 1 }

private fun first(month: Int) = day("${month / MONTHS}-${(month % MONTHS + 1).toString().padStart(2, '0')}-01")
