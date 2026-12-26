package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals

class DailyReminderTest {
    @Test
    fun aDayEndsAtLocalMidnight() {
        val midnight = 20_000 * 86_400_000L
        assertEquals(20_000, day(midnight, 0))
        assertEquals(19_999, day(midnight - 1, 0))
        assertEquals(20_000, day(midnight - 1, 60))
        assertEquals(19_999, day(midnight, -300))
    }
}
