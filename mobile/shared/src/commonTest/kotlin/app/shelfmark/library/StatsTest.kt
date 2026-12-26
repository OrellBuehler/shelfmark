package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class StatsTest {
    private val stats =
        Stats(
            seconds = 5_000_000,
            pages = 12_345,
            streak = 1,
            longestStreak = 12,
            goalStreak = 3,
            today = 20_812,
            days = listOf(Day(20_781, 600, 10), Day(20_788, 3_900, 40, true), Day(20_812, 60, 1, false)),
            goals = mapOf("secondsDay" to 1_800, "booksYear" to 4),
            progress = Achieved(Amount(60, 1), Amount(60, days = 1), Amount(3_960), Amount(4_560, books = 5)),
            months = emptyList(),
            devices = emptyList(),
            years = emptyList(),
            finished = listOf(Finished(1, "Alice", listOf("Lewis Carroll"), "2026-12-01"), Finished(2, date = "2026-12-01")),
            books = emptyList(),
        )

    @Test
    fun aMonthStartsOnItsWeekday() {
        val sheet = stats.sheet(0)
        assertEquals(1 to 31, sheet.blanks to sheet.cells.size)
        assertEquals(20_788, sheet.first)
        assertEquals("2 days, 1 h 6 min", sheet.text)
        assertEquals(
            "1 h 5 min, 40 pages, goal reached\nFinished: Alice\nFinished: A book no longer in the library",
            sheet.cells.first().text,
        )
        assertEquals("Nothing read", sheet.cells[1].text)
        assertEquals(listOf(26, 27, 28, 29, 30, 31), sheet.cells.filter { it.isAhead }.map { it.number })
        assertEquals(1, stats.monthsBack)
        assertEquals(6 to 30, stats.sheet(1).let { it.blanks to it.cells.size })
        assertEquals("1 day, 10 min", stats.sheet(1).text)
        assertEquals(29, stats.sheet(34).cells.size)
        assertEquals("Nothing read", stats.sheet(34).text)
    }

    @Test
    fun listeningIsShownNextToReading() {
        assertNull(stats.totals.find { it.name == "Time listened" })
        val heard = stats.copy(listened = 7_200, days = listOf(Day(20_788, 0, 0, true, 1_200), Day(20_789, 600, 9, null, 60)))
        assertEquals(Fact("Time listened", "2 h"), heard.totals[1])
        val sheet = heard.sheet(0)
        assertEquals("2 days, 10 min, 21 min listened", sheet.text)
        assertEquals(
            listOf("20 min listened, goal reached", "10 min, 9 pages, 1 min listened"),
            sheet.cells.take(2).map { it.text.substringBefore('\n') },
        )
        assertEquals("2 h listened, 3 days", MonthRead("2026-12", 0, 0, 3, 7_200).text)
        assertEquals("1 book, 0 min, 0 pages", YearRead(2026, 0, 0, 0, 1).fact.value)
    }

    @Test
    fun goalsAreCounted() {
        val (minutes, pages, _, _, books) = stats.aims
        assertEquals("30 min" to "1 min", minutes.text to minutes.doneText)
        assertEquals(listOf(false, true), listOf(minutes.isReached, books.isReached))
        assertEquals(listOf(1f / 30, 0f, 1f), listOf(minutes.part, pages.part, books.part))
        assertEquals(
            listOf("35 min", "25 min", "25 min"),
            listOf(minutes.more(), minutes.less(), minutes.copy(amount = 1_640).less()).map {
                it.text
            },
        )
        assertEquals(listOf("20 pages", "Off", "Off"), listOf(pages.more(), pages.copy(amount = 3).less(), pages.less()).map { it.text })
        assertEquals("365 books", books.copy(amount = 365).more().text)
    }

    @Test
    fun numbersAreShort() {
        assertEquals(
            listOf("1,389 h", "12,345", "1 day", "12 days", "3 days"),
            stats.totals.map { it.value },
        )
        assertEquals(listOf("0 min", "59 min", "1 h", "2 h 1 min"), listOf(0L, 3_560, 3_590, 7_260).map(::duration))
        assertNull(stats.copy(goals = emptyMap()).totals.find { it.name == "Daily goal streak" })
    }

    @Test
    fun aWeekIsComparedWithTheOneBefore() {
        val week =
            stats.copy(
                today = 20_811,
                days =
                    listOf(
                        Day(20_802, 700, 10),
                        Day(20_806, 1_800, 20, true),
                        Day(20_808, 3_600, 40, true, 600),
                        Day(20_810, 900, 10, false),
                    ),
                finished = listOf(Finished(1, "Alice", date = "2026-12-23")),
            )
        assertEquals(1, week.back(Term.Week))
        val now = week.period(Term.Week, 0)
        assertEquals(listOf(20_808L, 20_814L), listOf(now.first, now.last))
        assertEquals(listOf<Long>(4_200, 0, 900, 0, 0, 0, 0), now.bars.map { it.total })
        assertEquals(listOf(false, false, false, false, true, true, true), now.bars.map { it.isAhead })
        assertEquals(listOf(true, false), now.bars.take(2).map { it.isMet })
        assertEquals("21 min", now.averageText)
        assertEquals("257% more than the week before", now.change)
        assertEquals(
            listOf("1 h 15 min", "10 min", "50", "2 of 4", "1 day", "1"),
            now.facts.map { it.value },
        )
        assertEquals("1 h, 40 pages, 10 min listened" to "Nothing read", now.bars[0].text to now.bars[1].text)
        assertNull(week.period(Term.Week, 1).change)
        assertEquals(
            "2 of 7",
            week
                .period(Term.Week, 1)
                .facts
                .first { it.name == "Days with reading" }
                .value,
        )
    }

    @Test
    fun aYearHasTwelveMonths() {
        val year = stats.period(Term.Year, 0)
        assertEquals(12, year.bars.size)
        assertEquals(20_788, year.bars.last().first)
        assertEquals(listOf<Long>(600, 3_960), year.bars.takeLast(2).map { it.total })
        assertEquals(31, stats.period(Term.Month, 0).bars.size)
        assertEquals(1, stats.back(Term.Month))
        assertEquals(0, stats.back(Term.Year))
    }

    @Test
    fun weekdaysShowWhenMostIsRead() {
        val days = listOf(Day(20_802, 1_200, 5), Day(20_804, 600, 4), Day(20_811, 1_200, 6))
        val read = stats.copy(days = days)
        assertEquals(listOf<Long>(0, 600, 0, 900, 0, 0, 0), read.weekdays.map { it.total })
        assertEquals("Most on Thursdays, 15 min on average", read.favorite)
        assertEquals("20 min", read.records.first().value)
        assertEquals(emptyList(), stats.copy(days = emptyList()).records)
        assertNull(stats.copy(days = emptyList()).favorite)
    }

    @Test
    fun aComparisonIsShort() {
        assertEquals("As much as the month before", change(1_000, 1_001, Term.Month))
        assertEquals("50% less than the year before", change(500, 1_000, Term.Year))
        assertNull(change(500, 0, Term.Year))
    }

    @Test
    fun aDeviceKnowsWhenItWasLastUsed() {
        val kindle = DeviceRead("Kindle", 7_200, 90, 600, "2026-12-01")
        assertEquals(20_788, kindle.lastDay)
        assertEquals("10 min in the last 30 days", kindle.recentText)
        assertNull(DeviceRead(seconds = 60, pages = 1).recentText)
    }

    @Test
    fun aBookShowsTheTimeSpentWithIt() {
        val both = stats.copy(books = listOf(BookRead(1, "Alice", 3_600, 50)), audiobooks = listOf(AudiobookHeard(4, "Alice", 600)))
        assertEquals("1 h, 50 pages, 10 min listened", both.spent(Entry(1, "Alice", audiobookId = 4)))
        assertNull(both.spent(Entry(2, "Émile")))
    }
}
