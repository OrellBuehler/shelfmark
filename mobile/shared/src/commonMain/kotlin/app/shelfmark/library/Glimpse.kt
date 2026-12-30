package app.shelfmark.library

private const val AHEAD = 2

data class Glimpse(
    val hasAccount: Boolean,
    val book: Started?,
    val left: String?,
    val days: List<Tally>,
    val appearance: Appearance,
) {
    val detail get() = book?.let { listOfNotNull(it.text, left).joinToString(" · ") }
}

data class Tally(
    val day: Long,
    val seconds: Long,
    val goal: Long,
    val streak: Int,
) {
    val time get() = duration(seconds)
    val aim get() = if (goal > 0) "of ${duration(goal)}" else null
    val part get() = if (goal > 0) (seconds.toFloat() / goal).coerceAtMost(1f) else 0f
    val row get() = if (streak > 0) "${count(streak.toLong(), "day")} in a row" else null
}

internal data class Spent(
    val day: Long,
    val seconds: Long,
)

internal fun tallies(
    stats: Stats?,
    more: List<Spent>,
    today: Long,
): List<Tally> {
    var last = stats?.days?.lastOrNull()?.day
    var streak = stats?.streak ?: 0
    more.filter { it.seconds > 0 }.map { it.day }.distinct().sorted().forEach { day ->
        val before = last
        if (before != null && day <= before) return@forEach
        streak = if (day - 1 == before) streak + 1 else 1
        last = day
    }
    val goal = stats?.aims?.first { it.kind == GoalKind.Minutes }?.amount ?: 0
    return (today..today + AHEAD).map { day ->
        val counted = stats?.days?.find { it.day == day }?.total ?: 0
        val isKept = last?.let { it >= day - 1 } == true
        Tally(day, counted + more.filter { it.day == day }.sumOf { it.seconds }, goal, if (isKept) streak else 0)
    }
}
