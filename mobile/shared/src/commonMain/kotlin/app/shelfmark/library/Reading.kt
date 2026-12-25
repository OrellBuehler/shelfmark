package app.shelfmark.library

import app.shelfmark.reader.Place

private const val SHORTEST = 5L
private const val LONGEST = 120L
private const val SETTLING = 10_000L
private const val NEAR = 0.02

data class Spot(
    val place: Place,
    val at: Long,
    val device: String? = null,
    val back: Place? = null,
)

internal data class Read(
    val start: Long,
    val seconds: Long,
    val from: Double,
    val to: Double,
)

class Reading internal constructor(
    private var place: Place?,
    private val now: () -> Long,
    private val onPlace: (Place, Long) -> Unit,
    private val onRead: (Read) -> Unit,
) {
    private var opened = now()
    private var since: Long? = null

    fun reached(next: Place) {
        val before = place?.takeIf { since != null }
        if (before == next) return
        finish(next)
        place = next
        since = now()
        if (before != null && !settles(before, next)) onPlace(next, now())
    }

    fun follow(place: Place) {
        finish()
        this.place = place
        opened = now()
        since = opened
    }

    fun choose(place: Place) {
        follow(place)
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
        if (seconds >= SHORTEST) onRead(Read(start, seconds, from, to))
    }
}
