package app.shelfmark.library

import kotlinx.serialization.Serializable

private const val DAY = 86_400_000L
private const val MINUTE = 60_000L

@Serializable
data class DailyReminder(
    val on: Boolean = false,
    val minute: Int = 20 * 60,
)

internal fun day(
    time: Long,
    offset: Int,
) = (time + offset * MINUTE).floorDiv(DAY)
