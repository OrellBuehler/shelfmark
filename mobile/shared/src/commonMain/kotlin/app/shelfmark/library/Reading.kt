package app.shelfmark.library

import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Place
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

private const val SHORTEST = 5L
private const val LONGEST = 120L
private const val SETTLING = 10_000L
private const val NEAR = 0.02
private const val FAR = 0.03
private const val CLOSE = 0.0001
private const val ENOUGH = 120.0
private const val SLACK = 0.001

fun List<Chapter>.chapterAt(progress: Double) = lastOrNull { it.start != null && it.start <= progress + CLOSE }

data class Spot(
    val place: Place,
    val at: Long,
    val device: String? = null,
    val back: Place? = null,
)

data class Outlook(
    val chapter: Chapter?,
    val chapterMinutes: Int?,
    val bookMinutes: Int?,
    val page: Int?,
    val pages: Int?,
)

data class Reminder(
    val minutes: Int?,
    internal val until: Long?,
    internal val end: Double?,
)

internal data class Pace(
    val seconds: Double = 0.0,
    val fraction: Double = 0.0,
    val pages: Int? = null,
)

internal data class Read(
    val start: Long,
    val seconds: Long,
    val from: Double,
    val to: Double,
)

class Reading internal constructor(
    private var place: Place?,
    private val pace: () -> Pace,
    private val now: () -> Long,
    private val onPlace: (Place, Long) -> Unit,
    private val onRead: (Read) -> Unit,
    skipped: Set<String> = emptySet(),
    private val onSkip: (Set<String>) -> Unit = {},
    private val onCount: (Int) -> Unit = {},
) {
    private var opened = now()
    private var jumped = opened
    private var since: Long? = null
    var back: Place? = null
        private set
    var reminder: Reminder? = null
        private set
    var skipped = skipped
        private set
    private var sheets: Int? = null
    private var leaves = false
    private var visited: Place? = null
    private var arrives = false
    var isVisit = false
        private set

    fun reached(next: Place) {
        val before = place?.takeIf { since != null }
        if (arrives && visited?.let { next.isUpTo(it) } == false) visited = next
        arrives = false
        if (before == next) return
        visited = visited?.takeIf { next.isUpTo(it, SLACK) }
        isVisit = leaves || visited != null
        leaves = false
        finish(next)
        place = next
        since = now()
        if (before == null || visited != null || settles(before, next)) return
        if (now() - jumped >= SETTLING && abs(next.totalProgression - before.totalProgression) > FAR) {
            back = before
            jumped = now()
        }
        onPlace(next, now())
    }

    fun count(sheets: Int) {
        this.sheets = sheets
        onCount(sheets)
    }

    fun leave() {
        if (visited == null) back = place
        visited = null
        jumped = now()
        leaves = true
    }

    fun visit(place: Place) {
        back = this.place
        this.place = place
        jumped = now()
        visited = place
        arrives = true
        isVisit = true
    }

    fun stays(newest: Place): Boolean {
        if (visited == null) return false
        back = newest
        return true
    }

    fun outlook(
        chapters: List<Chapter>,
        at: Double,
    ): Outlook {
        val chapter = chapters.chapterAt(at)
        val page = page(at)
        val all = sheets ?: pace().pages
        val counted = all?.let { ceil((chapters.countedEnd() - CLOSE) * it).toInt().coerceIn(1, it) }
        return Outlook(
            chapter = chapter,
            chapterMinutes = chapter?.let { minutes(chapters.end(at) - at) },
            bookMinutes = minutes(chapters.left(at)),
            page = page,
            pages = if (page != null && counted != null && page > counted) all else counted,
        )
    }

    fun counts(chapters: List<Chapter>): List<Boolean> {
        var out: Int? = null
        return chapters.map { chapter ->
            if (out?.let { chapter.level <= it } != false) out = chapter.level.takeIf { chapter.key in skipped }
            out == null
        }
    }

    fun setCounts(
        chapters: List<Chapter>,
        index: Int,
        on: Boolean,
    ) {
        val chapter = chapters[index]
        var level = chapter.level
        val above = chapters.take(index).reversed().filter { before -> (before.level < level).also { if (it) level = before.level } }
        skipped = if (on) skipped - (above + chapter).map { it.key }.toSet() else skipped + chapter.key
        onSkip(skipped)
    }

    fun isOver(
        chapters: List<Chapter>,
        end: Double,
    ): Boolean {
        val last = chapters.countedEnd()
        return last < 1 && end + CLOSE >= last && (place?.totalProgression ?: 1.0) < last
    }

    fun page(at: Double): Int? {
        sheets?.let { return (at * it).roundToInt().coerceIn(1, it) }
        val pages = pace().pages ?: return null
        return ((at + CLOSE) * pages).toInt().coerceIn(0, pages - 1) + 1
    }

    fun remind(minutes: Int) {
        reminder = Reminder(minutes, now() + minutes * 60_000L, null)
    }

    fun remindAfterChapter(chapters: List<Chapter>) {
        reminder = Reminder(null, null, chapters.end(place?.totalProgression ?: 0.0))
    }

    fun forgetReminder() {
        reminder = null
    }

    fun isTimeUp(): Boolean {
        val set = reminder ?: return false
        val at = place?.totalProgression ?: 0.0
        return set.until?.let { now() >= it } ?: (at + CLOSE >= (set.end ?: 1.0))
    }

    private fun List<Chapter>.end(at: Double) = mapNotNull { it.start }.filter { it > at + CLOSE }.minOrNull() ?: 1.0

    private val Chapter.key get() = "$href $title"

    private fun List<Chapter>.gaps() =
        mapIndexedNotNull { index, chapter ->
            val start = chapter.start?.takeIf { chapter.key in skipped } ?: return@mapIndexedNotNull null
            start to (drop(index + 1).firstOrNull { it.level <= chapter.level && it.start != null && it.start > start }?.start ?: 1.0)
        }.sortedBy { it.first }

    private fun List<Chapter>.countedEnd(): Double =
        gaps().foldRight(1.0) { (start, end), last -> if (end >= last) minOf(start, last) else last }.takeIf { it > 0 } ?: 1.0

    private fun List<Chapter>.left(at: Double): Double {
        var from = at
        val before =
            gaps().sumOf { (start, end) ->
                (start - from).coerceAtLeast(0.0).also { from = maxOf(from, end) }
            }
        return before + 1 - from
    }

    private fun minutes(fraction: Double): Int? {
        val pace = pace()
        if (pace.seconds < ENOUGH || pace.fraction <= 0 || fraction <= 0) return null
        return (fraction * pace.seconds / pace.fraction / 60).roundToInt().coerceAtLeast(1)
    }

    fun follow(place: Place) {
        finish()
        visited = null
        this.place = place
        opened = now()
        jumped = opened
        since = opened
    }

    fun choose(place: Place) {
        follow(place)
        back = null
        onPlace(place, opened)
    }

    fun pause() {
        finish()
        since = null
    }

    fun resume() {
        if (since == null) since = now()
    }

    private fun settles(
        before: Place,
        next: Place,
    ) = now() - opened < SETTLING && next.isUpTo(before)

    private fun Place.isUpTo(
        other: Place,
        slack: Double = 0.0,
    ) = if (href == other.href) progression <= other.progression + slack else totalProgression <= other.totalProgression

    private fun finish(next: Place? = null) {
        val here = place?.totalProgression ?: return
        val start = since ?: return
        val seconds = ((now() - start) / 1000).coerceAtMost(LONGEST)
        if (seconds < SHORTEST || visited != null) return
        val from = sheets?.let { (here - 1.0 / it).coerceAtLeast(0.0) } ?: here
        val to = if (sheets != null) here else next?.totalProgression?.takeIf { it - from in 0.0..NEAR } ?: from
        onRead(Read(start, seconds, from, to))
    }
}
