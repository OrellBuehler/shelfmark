package app.shelfmark.epub

import kotlin.math.abs
import kotlin.math.exp

private const val FRICTION = 2.2
private const val STIFFNESS = 14.0
private const val SLOWEST = 30.0
private const val STEP = 0.85

internal class Strip(
    private val height: Int,
) {
    var offset = 0.0
    var start: Int? = null
    var end: Int? = null

    private val tops = mutableMapOf<Int, Int>()
    private val bottoms = mutableMapOf<Int, Int>()
    private var speed = 0.0
    private var goal: Double? = null

    val rests get() = speed == 0.0 && goal == null
    val flings get() = speed != 0.0 && goal == null

    private val least get() = start?.toDouble()
    private val most get() = end?.let { maxOf(it - height, start ?: Int.MIN_VALUE).toDouble() }

    fun top(index: Int) = tops[index]

    fun bottom(index: Int) = bottoms[index]

    fun place(pages: Map<Int, Page>) {
        if (tops.isEmpty()) put(0, 0, pages.getValue(0))
        while (true) {
            val index = tops.keys.max()
            put(index + 1, bottoms.getValue(index), pages[index + 1] ?: break)
        }
        while (true) {
            val index = tops.keys.min()
            val page = pages[index - 1] ?: break
            put(index - 1, tops.getValue(index) - page.height.toInt(), page)
        }
    }

    private fun put(
        index: Int,
        top: Int,
        page: Page,
    ) {
        tops[index] = top
        bottoms[index] = top + page.height.toInt()
    }

    fun indexAt(y: Double): Int? = tops.keys.filter { tops.getValue(it) <= y }.maxOrNull() ?: tops.keys.minOrNull()

    fun missing(
        from: Int,
        first: Int,
        last: Int,
        isLoaded: (Int) -> Boolean,
    ): Int? {
        val below =
            generateSequence(from) { it + 1 }
                .takeWhile { it <= last && (tops[it] ?: bottoms[it - 1] ?: 0) < offset + 2 * height }
                .firstOrNull { !isLoaded(it) }
        return below ?: generateSequence(from - 1) { it - 1 }
            .takeWhile { it >= first && (bottoms[it] ?: tops[it + 1] ?: 0) > offset - height }
            .firstOrNull { !isLoaded(it) }
    }

    fun isNear(index: Int): Boolean {
        val top = tops[index] ?: return false
        return top < offset + 3 * height && bottoms.getValue(index) > offset - 2 * height
    }

    fun canMove(forward: Boolean) = if (forward) most.let { it == null || offset < it - 1 } else least.let { it == null || offset > it + 1 }

    fun clamp() {
        offset = inside(offset)
    }

    private fun inside(y: Double) = y.coerceAtMost(most ?: y).coerceAtLeast(least ?: y)

    fun drag(by: Double) {
        if (go(offset + by)) clamp()
    }

    fun fling(speed: Double) {
        this.speed = if (abs(speed) < SLOWEST * 3 || !canMove(speed > 0)) 0.0 else speed
    }

    fun turn(forward: Boolean) {
        val step = if (forward) STEP * height else -STEP * height
        goal = inside((goal ?: offset) + step)
    }

    fun goTo(y: Int) {
        goal = inside(y.toDouble())
    }

    fun shows(
        y: Int,
        margin: Int,
    ) = (goal ?: offset).let { y >= it - 1 && y < it + height * STEP - margin }

    fun stop() {
        speed = 0.0
        goal = null
    }

    fun finish() {
        goal?.let(::go)
        clamp()
        stop()
    }

    fun move(seconds: Double) {
        val goal = goal
        val before = offset
        if (goal == null) {
            if (go(offset + speed * seconds)) speed *= exp(-FRICTION * seconds)
            if (abs(speed) < SLOWEST) speed = 0.0
        } else {
            val distance = offset - goal
            val pull = speed + STIFFNESS * distance
            val fade = exp(-STIFFNESS * seconds)
            if (go(goal + (distance + pull * seconds) * fade)) speed = (speed - pull * STIFFNESS * seconds) * fade
            if (abs(offset - goal) < 0.5 && abs(speed) < SLOWEST) {
                offset = goal
                stop()
            }
        }
        clamp()
        val stuck = offset >= before && !canMove(forward = true) || offset <= before && !canMove(forward = false)
        if (stuck && !rests) stop()
    }

    private fun go(to: Double): Boolean {
        val lowest = tops.values.min().toDouble()
        val highest = bottoms.values.max().toDouble() - height
        val reached = if (to > offset) to.coerceAtMost(maxOf(offset, highest)) else to.coerceAtLeast(minOf(offset, lowest))
        offset = reached
        return reached == to
    }
}
