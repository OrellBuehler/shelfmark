package app.shelfmark.library

import kotlin.math.roundToInt

private const val DONE = 0.995
private const val MOST = 12

data class Started(
    val entry: Entry,
    val fraction: Double,
    val at: Long,
    val listens: Boolean = false,
) {
    val text get() =
        entry.audio
            ?.takeIf { listens && it.durationMs > 0 }
            ?.let { "${duration((it.durationMs * (1 - fraction) / 1000).toLong())} left" }
            ?: "${(fraction * 100).roundToInt()}%"
    val label get() = "Continue ${entry.title}, $text"
}

internal fun started(
    entries: List<Entry>,
    spots: Map<Long, Spot>,
    heard: Map<Long, Heard>,
) = entries
    .filter { it.state != Status.Read }
    .mapNotNull { entry ->
        val spot = spots[entry.id]?.takeIf { entry.readable }?.let { Started(entry, it.place.totalProgression, it.at) }
        val listening =
            heard[entry.audiobookId]?.takeIf { entry.playable && it.position > 0 }?.let {
                Started(
                    entry,
                    it.fraction,
                    it.at,
                    listens = true,
                )
            }
        listOfNotNull(spot, listening).maxByOrNull { it.at }
    }.filter { it.fraction < DONE }
    .sortedByDescending { it.at }
    .take(MOST)
