package app.shelfmark.reader

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource

class FrameMeter {
    private var last: Double? = null
    var frames = 0
        private set
    var missed = 0
        private set
    var longest = 0.0
        private set

    fun reset() {
        last = null
        frames = 0
        missed = 0
        longest = 0.0
    }

    fun frame(
        at: Double,
        interval: Double,
    ) {
        val before = last
        last = at
        if (before == null || interval <= 0) return
        val gap = at - before
        frames++
        missed += ((gap / interval).roundToInt() - 1).coerceAtLeast(0)
        longest = maxOf(longest, gap)
    }
}

data class PageTurnReport(
    val turns: Int,
    val lostTaps: Int?,
    val turnMilliseconds: Int,
    val frames: Int,
    val missedFrames: Int,
    val longestFrameMilliseconds: Int,
)

class PageTurnTest internal constructor(
    private val engine: ReaderEngine,
    private val meter: FrameMeter,
    private val time: TimeSource,
) {
    constructor(engine: ReaderEngine, meter: FrameMeter) : this(engine, meter, TimeSource.Monotonic)

    fun start(done: (PageTurnReport?) -> Unit): Job = CoroutineScope(Dispatchers.Main).launch { done(run()) }

    suspend fun run(): PageTurnReport? {
        val start = engine.place ?: return null
        val stops = mutableListOf(start)
        var waited = 0L
        meter.reset()
        while (stops.size <= TURNS) {
            val took = turnAndWait() ?: break
            waited += took
            stops += engine.place ?: return null
        }
        val done = stops.size - 1
        if (done == 0) return null
        val frames = meter.frames
        val missed = meter.missed
        val longest = meter.longest

        val lost = if (done > 1) lostTaps(stops) else null
        engine.goTo(start)
        return PageTurnReport(
            turns = done,
            lostTaps = lost,
            turnMilliseconds = (waited / done).toInt(),
            frames = frames,
            missedFrames = missed,
            longestFrameMilliseconds = (longest * 1000).roundToInt(),
        )
    }

    private suspend fun lostTaps(stops: List<Place>): Int? {
        engine.goTo(stops.first())
        val mark = time.markNow()
        while (closest(stops) != 0) {
            if (mark.elapsedNow() > TIMEOUT) return null
            delay(POLL)
        }
        settle()
        val taps = stops.size - 2
        repeat(taps) {
            engine.turn(forward = true)
            delay(GAP)
        }
        settle(QUIET) { closest(stops) == taps }
        settle()
        return closest(stops)?.let { taps - it }
    }

    private fun closest(stops: List<Place>): Int? {
        val now = engine.place ?: return null
        return stops.indices.minBy { distance(stops[it], now) }
    }

    private suspend fun turnAndWait(): Long? {
        val before = engine.place
        val mark = time.markNow()
        engine.turn(forward = true)
        while (engine.place == before) {
            if (mark.elapsedNow() > TIMEOUT) return null
            delay(POLL)
        }
        val took = mark.elapsedNow().inWholeMilliseconds
        settle()
        return took
    }

    private suspend fun settle(
        quiet: Long = STILL,
        arrived: () -> Boolean = { false },
    ) {
        var seen = engine.place
        var still = 0L
        while (still < quiet && !arrived()) {
            delay(POLL)
            val now = engine.place
            still = if (now == seen) still + POLL else 0
            seen = now
        }
    }

    private fun distance(
        a: Place,
        b: Place,
    ) = if (a.href == b.href) abs(a.progression - b.progression) else 1 + abs(a.totalProgression - b.totalProgression)

    private companion object {
        const val TURNS = 20
        const val GAP = 150L
        const val POLL = 8L
        const val STILL = 400L
        const val QUIET = 30_000L
        val TIMEOUT = 60.seconds
    }
}
