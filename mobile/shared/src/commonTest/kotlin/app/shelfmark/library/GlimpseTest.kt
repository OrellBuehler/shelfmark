package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class GlimpseTest {
    private val stats =
        Stats(
            seconds = 5_000,
            pages = 60,
            streak = 4,
            longestStreak = 4,
            goalStreak = 0,
            today = 100,
            days = listOf(Day(98, 600, 10), Day(99, 900, 12, listened = 300)),
            goals = mapOf("secondsDay" to 1_800),
            progress = Achieved(Amount(), Amount(), Amount(), Amount()),
            months = emptyList(),
            devices = emptyList(),
            years = emptyList(),
            finished = emptyList(),
            books = emptyList(),
        )

    private fun streaks(
        today: Long,
        vararg read: Long,
    ) = tallies(stats, read.map { Spent(it, 60) }, today).map { it.streak }

    @Test
    fun aStreakEndsAfterADayWithoutReading() {
        assertEquals(listOf(4, 0, 0), streaks(100))
        assertEquals(listOf(0, 0, 0), streaks(101))
        assertEquals(listOf(4, 4, 0), streaks(99))
    }

    @Test
    fun readingSinceTheServerCountedGoesOnWithTheStreak() {
        assertEquals(listOf(5, 5, 0), streaks(100, 100, 100))
        assertEquals(listOf(6, 6, 0), streaks(101, 101, 100))
        assertEquals(listOf(1, 1, 0), streaks(103, 103))
        assertEquals(listOf(1, 1, 0), tallies(null, listOf(Spent(100, 60)), 100).map { it.streak })
    }

    @Test
    fun timeCountsTowardsTheGoalOfItsDay() {
        val (yesterday, today) = tallies(stats, listOf(Spent(100, 600), Spent(100, 300), Spent(99, 60)), 99)
        assertEquals("21 min" to "of 30 min", yesterday.time to yesterday.aim)
        assertEquals("15 min" to 0.5f, today.time to today.part)
        assertEquals("5 days in a row", today.row)
        val none = tallies(null, emptyList(), 100).first()
        assertEquals("0 min" to 0f, none.time to none.part)
        assertNull(none.aim)
        assertNull(none.row)
    }
}
