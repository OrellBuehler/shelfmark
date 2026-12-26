package app.shelfmark.library

import kotlin.math.abs
import kotlin.math.roundToInt

enum class Term(
    val label: String,
) {
    Week("Week"),
    Month("Month"),
    Year("Year"),
    ;

    internal fun number(day: Long) =
        when (this) {
            Week -> ((day + 3) / 7).toInt()
            Month -> month(day)
            Year -> month(day) / 12
        }

    internal fun first(number: Int) =
        when (this) {
            Week -> number * 7L - 3
            Month -> monthStart(number)
            Year -> monthStart(number * 12)
        }

    internal fun steps(number: Int): List<Pair<Long, Long>> =
        when (this) {
            Year -> (0..11).map { monthStart(number * 12 + it) to monthStart(number * 12 + it + 1) }
            else -> (first(number)..<first(number + 1)).map { it to it + 1 }
        }
}

data class Bar(
    val first: Long,
    val seconds: Long,
    val listened: Long,
    val pages: Long,
    val isMet: Boolean = false,
    val isAhead: Boolean = false,
) {
    val total get() = seconds + listened
    val text get() = if (total == 0L && pages == 0L) "Nothing read" else spent(seconds, pages, listened)
}

data class Period(
    val term: Term,
    val first: Long,
    val last: Long,
    val bars: List<Bar>,
    val average: Long,
    val averagePages: Int,
    val change: String?,
    val facts: List<Fact>,
) {
    val longest get() = bars.maxOf { it.total }
    val mostPages get() = bars.maxOf { it.pages }
    val averageText get() = duration(average)
}

internal fun change(
    average: Long,
    usual: Long,
    term: Term,
): String? {
    if (usual == 0L) return null
    val percent = ((average - usual) * 100.0 / usual).roundToInt()
    val before = "than the ${term.label.lowercase()} before"
    return when {
        percent == 0 -> "As much as the ${term.label.lowercase()} before"
        percent > 0 -> "$percent% more $before"
        else -> "${abs(percent)}% less $before"
    }
}
