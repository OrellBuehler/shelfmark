package app.shelfmark.library

import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Place
import kotlin.math.abs
import kotlin.math.roundToInt

private const val SHORTEST = 5L
private const val LONGEST = 120L
private const val SETTLING = 10_000L
private const val NEAR = 0.02
private const val FAR = 0.03
private const val CLOSE = 0.0001
private const val ENOUGH = 120.0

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
) {
    private var opened = now()
    private var jumped = opened
    private var since: Long? = null
    var back: Place? = null
        private set
    var reminder: Reminder? = null
        private set

    fun reached(next: Place) {
        val before = place?.takeIf { since != null }
        if (before == next) return
        finish(next)
        place = next
        since = now()
        if (before == null || settles(before, next)) return
        if (now() - jumped >= SETTLING && abs(next.totalProgression - before.totalProgression) > FAR) {
            back = before
            jumped = now()
        }
        onPlace(next, now())
    }

    fun leave() {
        back = place
        jumped = now()
    }

    fun outlook(
        chapters: List<Chapter>,
        at: Double,
    ): Outlook {
        val chapter = chapters.lastOrNull { it.start != null && it.start <= at + CLOSE }
        return Outlook(chapter, chapter?.let { minutes(chapters.end(at) - at) }, minutes(1 - at), page(at), pace().pages)
    }

    fun page(at: Double): Int? {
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

    private fun minutes(fraction: Double): Int? {
        val pace = pace()
        if (pace.seconds < ENOUGH || pace.fraction <= 0) return null
        return (fraction * pace.seconds / pace.fraction / 60).roundToInt().coerceAtLeast(1)
    }

    fun follow(place: Place) {
        finish()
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
    ) = now() - opened < SETTLING &&
        if (next.href == before.href) next.progression <= before.progression else next.totalProgression <= before.totalProgression

    private fun finish(next: Place? = null) {
        val from = place?.totalProgression ?: return
        val start = since ?: return
        val seconds = ((now() - start) / 1000).coerceAtMost(LONGEST)
        val to = next?.totalProgression?.takeIf { it - from in 0.0..NEAR } ?: from
        if (seconds < SHORTEST) return
        onRead(Read(start, seconds, from, to))
    }
}
