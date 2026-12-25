package app.shelfmark.epub

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.view.HapticFeedbackConstants
import android.view.ViewConfiguration
import kotlin.math.abs
import kotlin.math.hypot

private const val TINT = 0x50
private const val KNOB = 10f
private const val REACH = 24f
private const val PUSH_PAGE = 700L
private const val PUSH_STRIP = 16L

class Selection(
    val range: TextRange,
    val text: String,
    val areas: List<RectF>,
)

private class Found(
    val range: TextRange,
    val text: String,
    val shades: Map<Int, Shade>,
)

private class Knob(
    val edge: RectF,
    val tip: Pair<Float, Float>,
    val center: Pair<Float, Float>,
)

internal class TextSelector(
    private val view: PagesView,
) {
    var color = 0x1F5FBFu
        set(value) {
            field = value
            view.invalidate()
        }
    var onSelect: (Selection?) -> Unit = {}

    val isActive get() = found != null
    var isHeld = false
        private set

    private val density = view.resources.displayMetrics.density
    private val slop = ViewConfiguration.get(view.context).scaledTouchSlop
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val push = Runnable { push() }

    private var found: Found? = null
    private var fixed: TextRange? = null
    private var turn = 0
    private var isBusy = false
    private var isStale = false
    private var told: List<RectF>? = null
    private var isMoving = false
    private var way = 0
    private var downX = 0f
    private var downY = 0f
    private var shiftX = 0f
    private var shiftY = 0f
    private var x = 0f
    private var y = 0f

    fun press(
        x: Float,
        y: Float,
    ) {
        val (page, spot) = view.touched(x, y) ?: return
        clear()
        hold(x, y, 0f, 0f)
        val current = turn
        view.query({ it.word(page, spot.x, spot.y) }) { word ->
            if (word == null || current != turn) return@query
            view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            fixed = word
            update(word)
        }
    }

    fun grab(
        x: Float,
        y: Float,
    ): Boolean {
        val range = found?.range ?: return false
        val (start, end) = knobs()
        val near = { knob: Knob? -> knob?.let { hypot(it.center.first - x, it.center.second - y) } ?: Float.MAX_VALUE }
        val isStart = near(start) < near(end)
        val knob = (if (isStart) start else end) ?: return false
        if (near(knob) > REACH * density) return false
        val at = if (isStart) range.end else range.start
        fixed = TextRange(range.section, at, at)
        hold(x, y, knob.edge.centerX() - x, knob.edge.centerY() - y)
        hide()
        return true
    }

    private fun hold(
        x: Float,
        y: Float,
        shiftX: Float,
        shiftY: Float,
    ) {
        isHeld = true
        isMoving = false
        way = 0
        downX = x
        downY = y
        this.shiftX = shiftX
        this.shiftY = shiftY
    }

    fun move(
        x: Float,
        y: Float,
    ) {
        this.x = x
        this.y = y
        isMoving = isMoving || abs(x - downX) > slop || abs(y - downY) > slop
        if (!isMoving) return
        refresh()
        val before = way
        way = view.wayAt(x, y)
        if (way != before) pushSoon()
    }

    private fun pushSoon() {
        view.removeCallbacks(push)
        if (way != 0) view.postDelayed(push, if (view.scrolls) PUSH_STRIP else PUSH_PAGE)
    }

    private fun push() {
        val range = found?.range ?: return
        if (view.push(way > 0, range.section)) refresh()
        pushSoon()
    }

    fun letGo() {
        isHeld = false
        isMoving = isStale
        view.removeCallbacks(push)
        settle()
    }

    fun tap(
        x: Float,
        y: Float,
    ): Boolean {
        if (!isActive) return false
        if (areas().any { it.contains(x, y) }) tell() else clear()
        return true
    }

    fun clear() {
        turn++
        found = null
        isHeld = false
        isBusy = false
        isStale = false
        view.removeCallbacks(push)
        hide()
        view.invalidate()
    }

    fun refresh() = found?.range?.let(::update)

    fun settle() {
        when {
            !isActive || isHeld -> Unit
            !view.rests -> hide()
            !isBusy && visible() != told -> tell()
        }
    }

    private fun update(range: TextRange) {
        isStale = isBusy
        if (isBusy) return
        isBusy = true
        val current = turn
        val fixed = fixed ?: range
        val touched = if (isMoving) view.touched(x + shiftX, y + shiftY) else null
        isMoving = isMoving && isHeld
        val pages = view.shownPages()
        view.query({ book ->
            val wider = touched?.let { (page, spot) -> book.extend(page, spot.x, spot.y, fixed) }
            val next = wider?.takeIf { it.start < it.end } ?: range
            Found(next, book.text(next), pages.mapValues { (_, page) -> book.shade(page, next) })
        }) { found ->
            if (current != turn) return@query
            isBusy = false
            this.found = found ?: this.found
            view.invalidate()
            if (isStale) refresh() else settle()
        }
    }

    private fun tell() {
        val found = found ?: return
        val areas = visible()
        told = areas
        onSelect(Selection(found.range, found.text, areas.map(::RectF)))
    }

    private fun hide() {
        if (told != null) onSelect(null)
        told = null
    }

    private fun visible() = areas().filter { it.intersect(0f, 0f, view.width.toFloat(), view.height.toFloat()) }

    private fun areas() =
        found?.shades.orEmpty().flatMap { (index, shade) ->
            shade.areas.mapNotNull { view.onScreen(index, it) }
        }

    private fun knobs(): Pair<Knob?, Knob?> {
        val shades = found?.shades.orEmpty()
        val start = shades.firstNotNullOfOrNull { (index, shade) -> shade.start?.let { knob(index, shade, it, isStart = true) } }
        val end = shades.firstNotNullOfOrNull { (index, shade) -> shade.end?.let { knob(index, shade, it, isStart = false) } }
        return start to end
    }

    private fun knob(
        index: Int,
        shade: Shade,
        edge: Area,
        isStart: Boolean,
    ): Knob? {
        val line = view.onScreen(index, edge) ?: return null
        val radius = KNOB * density
        if (edge.height == 0f) {
            val tip = (if (isStart) line.right else line.left) to line.top
            return Knob(line, tip, if (isStart) tip.first + radius to tip.second - radius else tip.first - radius to tip.second + radius)
        }
        val touches = { area: Area -> abs((if (isStart) area.x else area.x + area.width) - edge.x) < 1 && abs(area.y - edge.y) < 1 }
        val isLeft = shade.areas.any(touches) == isStart
        return Knob(line, line.left to line.bottom, line.left + (if (isLeft) -radius else radius) to line.bottom + radius)
    }

    fun draw(canvas: Canvas) {
        if (!isActive) return
        paint.color = color.toInt() and 0xFFFFFF or (TINT shl 24)
        val lines = Path()
        areas().forEach { lines.addRect(it, Path.Direction.CW) }
        canvas.drawPath(lines, paint)
        paint.color = color.toInt() or 0xFF000000.toInt()
        for (knob in knobs().toList().filterNotNull()) {
            val (x, y) = knob.center
            val path = Path()
            path.addCircle(x, y, KNOB * density, Path.Direction.CW)
            path.addRect(
                RectF(x, y, x, y).apply { union(knob.tip.first, knob.tip.second) },
                Path.Direction.CW,
            )
            canvas.drawPath(path, paint)
        }
    }
}
