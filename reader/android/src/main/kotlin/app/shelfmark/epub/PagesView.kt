package app.shelfmark.epub

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.PointF
import android.graphics.RectF
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import com.sun.jna.Native
import com.sun.jna.Pointer
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.roundToInt

private const val STIFFNESS = 20f
private const val FLING = 0.8f
private const val PULL = 0.25f
private const val EDGE = 0.3f
private const val SLOP = 8f
private const val LIFT = 64f
private const val PUSH = 6f
private const val CORNER = 0.15f
private const val BORDER = 0.08f

private class Sheet(
    val page: Page,
    val place: Locator,
    val bitmap: Bitmap,
    val links: List<Area>,
    val marks: List<Pair<Mark, List<Area>>>,
    val text: String,
    val spread: List<Page>,
    val part: Part?,
) {
    fun touches(range: TextRange?) = range != null && spread.any { it.touches(range) }

    fun suits(part: Part?) = part == this.part || !touches(part?.range) && !touches(this.part?.range)
}

private fun Page.touches(range: TextRange): Boolean {
    val (first, last) = start.toInt() to maxOf(start.toInt(), end.toInt() - 1)
    return section == range.section && range.start.toInt() <= last && maxOf(range.start.toInt(), range.end.toInt() - 1) >= first
}

private fun Area.contains(
    x: Float,
    y: Float,
    slop: Float = 0f,
) = x > this.x - slop && x < this.x + width + slop && y > this.y - slop && y < this.y + height + slop

private fun Page.isSame(other: Page) = section == other.section && index == other.index

private class Loaded(
    val pages: Map<Int, Page>,
    val sheets: Map<Int, Sheet>,
    val wanted: IntRange,
    val scrolling: Scrolling,
    val axis: ScrollDirection,
    val top: Int,
)

private class Line(
    val range: TextRange,
    val place: Locator,
    val page: Page,
)

class PagesView(
    context: Context,
) : View(context) {
    private val selector = TextSelector(this)

    var slide = true
    var edgesForward = false
    var onPage: (Page, Locator) -> Unit = { _, _ -> }
    var onTap: () -> Unit = {}
    var onPull: () -> Unit = {}
    var onHit: (Hit) -> Unit = {}
    var onMark: (Int, List<RectF>) -> Unit = { _, _ -> }
    var onSelect: (Selection?) -> Unit by selector::onSelect
    var selectionColor: UInt by selector::color
    var onError: (Exception) -> Unit = {}
    var tapped = PointF()
        private set
    var marks: List<Mark> = emptyList()
        set(value) {
            field = value
            startOver(moveTo = null)
        }

    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private val choreographer = Choreographer.getInstance()
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private val density = resources.displayMetrics.density

    private var reader: EpubReader? = null
    private var style: Style? = null
    private var direction = 1
    private var anchor: ((EpubReader) -> Page?)? = null

    private var pages = mutableMapOf<Int, Page>()
    private val sheets = mutableMapOf<Int, Sheet>()
    private val spare = ArrayDeque<Bitmap>()
    private var pixels: ByteBuffer? = null
    private var generation = 0
    private var fresh = false
    private var loading = false
    private var first = Int.MIN_VALUE
    private var last = Int.MAX_VALUE

    private var scrolling = Scrolling.NO
    private var axis = ScrollDirection.DOWN
    private var strip = Strip(0)
    private var shift: Int? = null
    private var asking = false
    private var asked = Double.NaN

    internal var narrator: Narrator? = null
    private var spoken: Part? = null
    private var color = 0u
    private var wandered = false
    private var arrivals = 0

    private var position = 0f
    private var velocity = 0f
    private var target = 0
    private var reported: Page? = null
    private var frameAt = 0L

    private var tracker: VelocityTracker? = null
    private var downX = 0f
    private var downY = 0f
    private var dragFrom: Float? = null
    private var dragX = 0f
    private var dragY = 0f
    private var crosses = false
    private var lifts = false
    private var pressed = false
    private val hold = Runnable { longPress() }

    internal val scrolls get() = scrolling != Scrolling.NO
    internal val rests get() = strip.rests && dragFrom == null && (scrolls || position == target.toFloat())
    private val margin get() = marginOf(style, axis)
    private val length get() = if (axis == ScrollDirection.DOWN) height else width
    private val ahead
        get() =
            when (axis) {
                ScrollDirection.DOWN -> direction
                ScrollDirection.LEFT -> -1
                ScrollDirection.RIGHT -> 1
            }

    init {
        isFocusable = true
    }

    fun open(
        reader: EpubReader,
        style: Style,
        place: Locator? = null,
    ) {
        this.reader = reader
        this.style = style
        direction = if (reader.info().rightToLeft) -1 else 1
        startOver { book -> place?.let { book.openLocator(it) } ?: book.firstPage() }
    }

    fun restyle(style: Style) {
        this.style = style
        startOver(moveTo = null)
    }

    fun goTo(place: Locator) = wander { it.openLocator(place) }

    fun goTo(href: String) = wander { it.openHref(href) }

    fun turn(forward: Boolean) {
        if (scrolls) return scrollOn(forward)
        turnTo(target + if (forward) 1 else -1, byHand = true)
    }

    private fun wander(to: (EpubReader) -> Page?) {
        wandered = true
        startOver(to)
    }

    private fun turnTo(
        index: Int,
        byHand: Boolean = false,
    ) {
        val next = index.coerceIn(first, last)
        if (next == target) return
        if (byHand) selector.clear()
        wandered = wandered || byHand
        target = next
        moved()
        if (slide) glide() else jumpToTarget()
    }

    internal fun speak(
        part: Part?,
        color: UInt,
    ) {
        spoken = part
        this.color = color
        load()
        if (part != null) reach(part.range.section, part.range.start)
    }

    internal fun follow(
        part: Part,
        share: Double,
    ) {
        val (section, start, end) = part.range
        if (!scrolls && sheets[target]?.touches(TextRange(section, maxOf(start, end) - minOf(1u, end), end)) == true) return
        reach(section, start + ((end - start).toDouble() * share.coerceIn(0.0, 1.0)).toUInt())
    }

    private fun reach(
        section: UInt,
        offset: UInt,
    ) {
        val known = if (scrolls) pages.toMap() else pages.filterKeys { abs(it - target) < 2 }
        val inSpreads = !scrolls
        val before = arrivals
        ask({ book ->
            val page = book.page(section, offset)
            val holds = { other: Page -> page.isSame(other) || inSpreads && book.spread(other).any(page::isSame) }
            page to known.entries.firstOrNull { runCatching { holds(it.value) }.getOrDefault(false) }?.key
        }) { (page, index) ->
            val top = index?.let(strip::top)
            when {
                wandered || arrivals != before || dragFrom != null || selector.isActive -> Unit

                index == target && !scrolls && !fresh -> Unit

                fresh || index == null || scrolls && top == null -> startOver { it.page(section, offset) }

                !scrolls -> turnTo(index)

                !strip.shows(top!! + page.at.toInt() - margin, margin) -> {
                    strip.goTo(top + page.at.toInt() - margin)
                    settle()
                }
            }
        }
    }

    internal fun shows(
        part: Part,
        answer: (Boolean) -> Unit,
    ) {
        if (!scrolls) return answer(sheets[target]?.touches(part.range) == true)
        val (section, start, end) = part.range
        query({ it.page(section, start) to it.page(section, maxOf(start + 1u, end) - 1u) }) { found ->
            val (from, to) =
                found
                    ?.toList()
                    .orEmpty()
                    .map { page -> lineOf(page) }
                    .ifEmpty { listOf(null, null) }
            answer(from != null && to != null && from < strip.offset + length && to >= strip.offset)
        }
    }

    private fun lineOf(page: Page): Int? {
        val index = pages.entries.firstOrNull { it.value.isSame(page) }?.key ?: return null
        return strip.top(index)?.plus(page.at.toInt())
    }

    internal fun firstPart(
        skip: Skip,
        answer: (Part?) -> Unit,
    ) {
        val page = pages[target] ?: return
        val spot = if (scrolls) strip.line(margin.toFloat()) else null
        query({ book ->
            val line = spot?.let { book.offsetNear(page, it.x, it.y) }
            if (line == null) book.partOn(page, skip) else book.partAt(line.section, line.start, skip)
        }, answer)
    }

    fun close() {
        narrator?.close()
        generation++
        worker.shutdown()
        reader = null
    }

    fun clearSelection() = selector.clear()

    private fun startOver(moveTo: ((EpubReader) -> Page?)?) {
        selector.clear()
        if (moveTo != null) {
            anchor = moveTo
            shift = null
        }
        generation++
        fresh = true
        loading = false
        asking = false
        load()
    }

    private fun scrollOn(forward: Boolean) {
        if (fresh) return
        if (!strip.canMove(forward)) {
            if (scrolling == Scrolling.CHAPTER) turnChapter(forward, fromStart = forward)
            return
        }
        wandered = true
        strip.turn(forward)
        settle()
    }

    private fun settle() {
        if (slide) {
            glide()
        } else {
            strip.finish()
            scrolled()
        }
    }

    private fun turnChapter(
        forward: Boolean,
        fromStart: Boolean = true,
    ) {
        val from = pages[target] ?: return
        ask({ book ->
            var page: Page? = if (forward) from else book.page(from.section, 0u)
            while (page != null && page.section == from.section) {
                page = if (forward) book.nextPage(page) else book.previousPage(page)
            }
            if (fromStart) page?.let { book.page(it.section, 0u) } else page
        }) { page -> wander { it.page(page.section, if (fromStart) 0u else page.end) } }
    }

    private fun arrive() {
        if (!wandered) return
        wandered = false
        arrivals++
        narrator?.moved()
    }

    private fun scrolled() {
        val top = strip.indexAt(strip.offset + margin) ?: return
        if (top != target) {
            target = top
            describe()
            findPlace()
        } else if (rests) {
            findPlace()
        }
        load()
        selector.settle()
        invalidate()
    }

    private fun describe() {
        contentDescription = sheets[target]?.text
    }

    private fun findPlace() {
        val page = pages[target] ?: return
        val book = reader ?: return
        val offset = strip.offset
        val spot = strip.line(margin.toFloat()) ?: return
        if (asking || fresh) return
        if (offset == asked) {
            if (rests) arrive()
            return
        }
        val current = generation
        asking = true
        worker.execute {
            val line =
                runCatching {
                    val range = book.offsetNear(page, spot.x, spot.y) ?: TextRange(page.section, page.start, page.start)
                    Line(range, book.locator(range), book.page(range.section, range.start))
                }.getOrNull()
            main.post {
                if (current != generation) return@post
                asking = false
                asked = offset
                if (line == null) return@post
                val near = pages.entries.firstOrNull { it.value.isSame(line.page) }
                shift = near?.let { strip.top(it.key) }?.let { (offset - it).roundToInt() - line.page.at.toInt() }
                anchor = { it.page(line.range.section, line.range.start) }
                onPage(page, line.place)
                if (rests) {
                    findPlace()
                    arrive()
                }
            }
        }
    }

    private fun keepPlace() {
        val page = pages[target] ?: return
        anchor = { it.page(page.section, page.start) }
    }

    private fun moved() {
        keepPlace()
        if (fresh) {
            generation++
            loading = false
        }
        report()
        load()
        invalidate()
    }

    private fun report() {
        val sheet = sheets[target] ?: return
        if (!fresh) arrive()
        if (fresh || sheet.page == reported) return
        reported = sheet.page
        contentDescription = sheet.text
        onPage(sheet.page, sheet.place)
    }

    private fun load() {
        val book = reader ?: return
        val look = style ?: return
        val anchor = anchor ?: return
        if (loading || width == 0 || height == 0) return
        val current = generation
        val known = if (fresh) emptyMap() else pages.toMap()
        val index =
            when {
                fresh -> 0
                scrolls -> strip.missing(target, first, last, ::isReady) ?: return
                else -> listOf(0, 1, -1, 2).map { target + it }.firstOrNull { it in first..last && !isReady(it) } ?: return
            }
        val screen = Screen(width.toUInt(), height.toUInt(), density)
        val restart = fresh
        val free = ArrayDeque<Bitmap>()
        while (spare.isNotEmpty() && (restart || free.isEmpty())) free.addLast(spare.removeFirst())
        val before = scrolling to axis
        val shift = shift
        val marks = marks
        val (part, color) = spoken to color
        val speaks = (context.getSystemService(AccessibilityManager::class.java)).isEnabled
        loading = true
        worker.execute {
            val result =
                runCatching {
                    if (restart) {
                        book.setScreen(screen)
                        book.setStyle(look)
                    }
                    if (book.speak(part, color) && !restart) return@runCatching null
                    val (way, axis) = if (restart) book.scrolling() to book.scrollDirection() else before
                    val found = known.toMutableMap()
                    if (restart) found[0] = anchor(book) ?: book.firstPage()
                    val inChapter = way == Scrolling.CHAPTER
                    val top = found.getValue(0).let { start(it, shift, marginOf(look, axis)) }
                    val wanted = if (restart && way != Scrolling.NO) visible(book, found, top, screen, axis, inChapter) else index..index
                    val drawn = mutableMapOf<Int, Sheet>()
                    for (at in wanted) {
                        val page = find(book, found, at, inChapter) ?: continue
                        drawn[at] = draw(book, page, marks, part, free.removeFirstOrNull(), speaks)
                    }
                    Loaded(found, drawn, wanted, way, axis, top)
                }
            main.post { finish(current, result) }
        }
    }

    private fun isReady(index: Int) = sheets[index]?.suits(spoken) == true

    private fun marginOf(
        style: Style?,
        axis: ScrollDirection,
    ): Int {
        val margin =
            when (axis) {
                ScrollDirection.DOWN -> style?.marginTop
                ScrollDirection.LEFT -> style?.marginRight
                ScrollDirection.RIGHT -> style?.marginLeft
            }
        return ((margin ?: 0f) * density).roundToInt()
    }

    private fun start(
        page: Page,
        shift: Int?,
        margin: Int,
    ): Int {
        val at = page.at.toInt()
        return when {
            shift != null -> at + shift
            page.index == 0u -> (at - margin).coerceAtLeast(0)
            else -> at - margin
        }
    }

    private fun visible(
        book: EpubReader,
        found: MutableMap<Int, Page>,
        start: Int,
        screen: Screen,
        axis: ScrollDirection,
        inChapter: Boolean,
    ): IntRange {
        val length = (if (axis == ScrollDirection.DOWN) screen.height else screen.width).toInt()
        var top = start
        var (above, below) = 0 to found.getValue(0).length(axis)
        var (from, to) = 0 to 0
        while (below < top + length) {
            to++
            val page = find(book, found, to, inChapter)
            if (page == null) top = below - length else below += page.length(axis)
        }
        while (above > top) {
            from--
            above -= find(book, found, from, inChapter)?.length(axis) ?: break
        }
        return from..to
    }

    private fun find(
        book: EpubReader,
        found: MutableMap<Int, Page>,
        index: Int,
        inChapter: Boolean,
    ): Page? {
        var at = found.keys.minBy { abs(it - index) }
        while (at != index) {
            val page = found.getValue(at)
            val ends = if (index > at) page.index + 1u == page.count else page.index == 0u
            if (inChapter && ends) return null
            val next = if (index > at) book.nextPage(page) else book.previousPage(page)
            at += if (index > at) 1 else -1
            found[at] = next ?: return null
        }
        return found[index]
    }

    private fun draw(
        book: EpubReader,
        page: Page,
        marks: List<Mark>,
        part: Part?,
        reuse: Bitmap?,
        speaks: Boolean,
    ): Sheet {
        val (width, height) = page.width.toInt() to page.height.toInt()
        val size = width * height * 4
        val buffer = pixels?.takeIf { it.capacity() >= size } ?: ByteBuffer.allocateDirect(size).also { pixels = it }
        val address = Pointer.nativeValue(Native.getDirectBufferPointer(buffer))
        book.renderInto(page, marks, address.toULong(), size.toULong())
        buffer.rewind()
        val bitmap =
            reuse?.takeIf { it.allocationByteCount >= size }?.apply { reconfigure(width, height, Bitmap.Config.ARGB_8888) }
                ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(buffer)
        bitmap.setHasAlpha(false)
        bitmap.prepareToDraw()
        val spread = book.spread(page)
        return Sheet(
            page = page,
            place = book.locator(TextRange(page.section, page.start, page.start)),
            bitmap = bitmap,
            links = book.links(page),
            marks = marks.filter { mark -> spread.any { it.touches(mark.range) } }.map { it to book.areas(page, it.range) },
            text = if (speaks) spread.joinToString("\n") { book.text(TextRange(it.section, it.start, it.end)) } else "",
            spread = spread,
            part = part,
        )
    }

    private fun finish(
        from: Int,
        result: Result<Loaded?>,
    ) {
        if (from != generation) return
        loading = false
        val loaded =
            result.getOrElse {
                onError(it as? Exception ?: throw it)
                return
            } ?: return startOver(moveTo = null)
        val restarted = fresh
        if (fresh) {
            fresh = false
            scrolling = loaded.scrolling
            axis = loaded.axis
            drop { true }
            first = Int.MIN_VALUE
            last = Int.MAX_VALUE
            position = 0f
            velocity = 0f
            target = 0
            reported = null
        }
        pages = loaded.pages.toMutableMap()
        loaded.sheets.forEach { (index, sheet) -> sheets.put(index, sheet)?.let { spare.addLast(it.bitmap) } }
        if (loaded.wanted.last !in pages && loaded.wanted.last > 0) last = pages.keys.max()
        if (loaded.wanted.first !in pages && loaded.wanted.first < 0) first = pages.keys.min()
        if (scrolling == Scrolling.CHAPTER) {
            pages.entries.find { it.value.index == 0u }?.let { first = it.key }
            pages.entries.find { it.value.index + 1u == it.value.count }?.let { last = it.key }
        }
        selector.refresh()
        if (scrolls) return finishStrip(loaded.top.takeIf { restarted })
        if (target !in first..last) {
            target = target.coerceIn(first, last)
            glide()
        }
        drop { abs(it - target) > 2 && abs(it - position) > 2 }
        if (target != 0) keepPlace()
        report()
        invalidate()
        load()
    }

    private fun finishStrip(top: Int?) {
        if (top != null) {
            strip = Strip(length, axis)
            strip.offset = top.toDouble()
            asked = Double.NaN
        }
        strip.place(pages)
        strip.start = strip.top(first)
        strip.end = strip.bottom(last)
        strip.clamp()
        drop { !strip.isNear(it) }
        describe()
        scrolled()
    }

    private fun drop(unwanted: (Int) -> Boolean) {
        sheets.keys.filter(unwanted).forEach { index ->
            sheets.remove(index)?.let { spare.addLast(it.bitmap) }
        }
        while (spare.size > 2) spare.removeFirst()
    }

    private fun jumpToTarget() {
        position = target.toFloat()
        velocity = 0f
        selector.settle()
        invalidate()
    }

    private fun glide() {
        if (frameAt != 0L) return
        frameAt = System.nanoTime()
        choreographer.postFrameCallback(::frame)
    }

    private fun frame(at: Long) {
        val seconds = ((at - frameAt) / 1e9f).coerceIn(0f, 0.1f)
        frameAt = 0
        if (dragFrom != null) return
        if (scrolls) {
            strip.move(seconds.toDouble())
            if (!strip.rests) {
                frameAt = at
                choreographer.postFrameCallback(::frame)
            }
            return scrolled()
        }
        val distance = position - target
        val pull = velocity + STIFFNESS * distance
        val fade = exp(-STIFFNESS * seconds)
        position = target + (distance + pull * seconds) * fade
        velocity = (velocity - pull * STIFFNESS * seconds) * fade
        invalidate()
        if (abs(position - target) * width < 0.5f && abs(velocity) * width < 20f) {
            jumpToTarget()
        } else {
            frameAt = at
            choreographer.postFrameCallback(::frame)
        }
    }

    override fun onDraw(canvas: Canvas) {
        canvas.drawColor((style?.background?.toInt() ?: 0xFFFFFF) or 0xFF000000.toInt())
        if (scrolls) {
            sheets.forEach { (index, sheet) ->
                val edge = strip.edge(index) ?: return@forEach
                if (edge >= length || edge + sheet.page.length(axis) <= 0) return@forEach
                val (left, top) = if (axis == ScrollDirection.DOWN) 0 to edge else edge to 0
                canvas.drawBitmap(sheet.bitmap, left.toFloat(), top.toFloat(), null)
            }
        } else {
            val left = floor(position).toInt()
            for (index in left..left + 1) {
                val sheet = sheets[index] ?: continue
                canvas.drawBitmap(sheet.bitmap, ((index - position) * width * direction).roundToInt().toFloat(), 0f, null)
            }
        }
        selector.draw(canvas)
    }

    override fun onSizeChanged(
        width: Int,
        height: Int,
        oldWidth: Int,
        oldHeight: Int,
    ) = startOver(moveTo = null)

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        val tracker = tracker ?: VelocityTracker.obtain().also { tracker = it }
        tracker.addMovement(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                pressed = !strip.flings
                crosses = false
                lifts = false
                if (!pressed) strip.stop()
                if (rests && selector.grab(event.x, event.y)) {
                    pressed = false
                    parent?.requestDisallowInterceptTouchEvent(true)
                }
                if (pressed) main.postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
            }

            MotionEvent.ACTION_MOVE -> if (selector.isHeld) selector.move(event.x, event.y) else drag(event)

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val tapped = pressed && event.actionMasked == MotionEvent.ACTION_UP
                pressed = false
                main.removeCallbacks(hold)
                when {
                    selector.isHeld -> selector.letGo()
                    dragFrom != null && scrolls -> releaseStrip(tracker)
                    crosses -> cross(event.x - downX, event.y - downY)
                    dragFrom != null -> release(tracker)
                    lifts && event.actionMasked == MotionEvent.ACTION_UP && downY - event.y > LIFT * density -> onPull()
                    tapped -> tap(event.x, event.y)
                }
                tracker.recycle()
                this.tracker = null
            }
        }
        return true
    }

    private fun drag(event: MotionEvent) {
        if (scrolls) return dragStrip(event)
        val (x, y) = event.x - downX to event.y - downY
        if (dragFrom == null && pressed && (abs(x) > touchSlop || abs(y) > touchSlop)) {
            pressed = false
            if (abs(x) > abs(y)) {
                selector.clear()
                dragFrom = position
                dragX = event.x
                parent?.requestDisallowInterceptTouchEvent(true)
            } else {
                lifts = y < 0
            }
        }
        val from = dragFrom ?: return
        val back = minOf(from, (target - 1).coerceAtLeast(first).toFloat())
        val forth = maxOf(from, (target + 1).coerceAtMost(last).toFloat())
        position = (from - (event.x - dragX) / width * direction).coerceIn(back, forth)
        invalidate()
    }

    private fun dragStrip(event: MotionEvent) {
        val (x, y) = event.x - downX to event.y - downY
        if (dragFrom == null && !crosses && (abs(x) > touchSlop || abs(y) > touchSlop)) {
            pressed = false
            if (abs(y) >= abs(x) == (axis == ScrollDirection.DOWN)) {
                strip.stop()
                dragFrom = 0f
                dragX = event.x
                dragY = event.y
                parent?.requestDisallowInterceptTouchEvent(true)
            } else {
                crosses = scrolling == Scrolling.CHAPTER
            }
        }
        if (dragFrom == null) return
        strip.drag(onward(event.x - dragX, event.y - dragY))
        dragX = event.x
        dragY = event.y
        scrolled()
    }

    private fun onward(
        x: Float,
        y: Float,
    ) = when (axis) {
        ScrollDirection.DOWN -> -y
        ScrollDirection.LEFT -> x
        ScrollDirection.RIGHT -> -x
    }.toDouble()

    private fun cross(
        x: Float,
        y: Float,
    ) {
        val down = axis == ScrollDirection.DOWN
        val (moved, room) = if (down) x * direction to width else y to height
        if (abs(moved) > room * PULL / 2) turnChapter(forward = moved < 0)
    }

    private fun releaseStrip(tracker: VelocityTracker) {
        tracker.computeCurrentVelocity(1000, ViewConfiguration.get(context).scaledMaximumFlingVelocity.toFloat())
        dragFrom = null
        wandered = true
        strip.fling(onward(tracker.xVelocity, tracker.yVelocity))
        if (strip.rests) scrolled() else glide()
    }

    private fun release(tracker: VelocityTracker) {
        tracker.computeCurrentVelocity(1000)
        velocity = -tracker.xVelocity / width * direction
        val pulled = position - (dragFrom ?: position)
        val step =
            when {
                pulled > 0 && velocity > FLING || pulled > PULL && velocity > -FLING -> 1
                pulled < 0 && velocity < -FLING || pulled < -PULL && velocity < FLING -> -1
                else -> 0
            }
        dragFrom = null
        target = (target + step).coerceIn(first, last)
        wandered = wandered || step != 0
        moved()
        glide()
    }

    private fun tap(
        x: Float,
        y: Float,
    ) {
        tapped = PointF(x, y)
        if (selector.tap(x, y)) return
        val spot = spot(x, y) ?: return
        val sheet = sheets[spot.index]
        val linked = sheet?.links.orEmpty().any { it.contains(spot.x, spot.y, SLOP * density) }
        val marked =
            listOf(0f, SLOP * density).firstNotNullOfOrNull { slop ->
                sheet?.marks.orEmpty().findLast { (_, areas) -> areas.any { it.contains(spot.x, spot.y, slop) } }
            }
        when {
            sheet != null && linked -> {
                ask({ it.hit(sheet.page, spot.x, spot.y) }) { hit ->
                    val narrator = narrator
                    when {
                        hit is Hit.Page -> wander { hit.page }
                        hit is Hit.Sound && narrator != null -> narrator.toggle(hit.part)
                        else -> onHit(hit)
                    }
                }
            }

            marked != null && marked.first in marks -> {
                onMark(marks.lastIndexOf(marked.first), marked.second.mapNotNull { onScreen(spot.index, it) })
            }

            x < width * EDGE -> turn(forward = edgesForward || ahead < 0)

            x > width * (1 - EDGE) -> turn(forward = edgesForward || ahead > 0)

            else -> onTap()
        }
    }

    private fun longPress() {
        if (!pressed || dragFrom != null) return
        pressed = false
        parent?.requestDisallowInterceptTouchEvent(true)
        selector.press(downX, downY)
    }

    internal fun touched(
        x: Float,
        y: Float,
    ): Pair<Page, Spot>? {
        val spot = spot(x, y) ?: return null
        return sheets[spot.index]?.page?.to(spot)
    }

    internal fun shownPages() = sheets.mapValues { it.value.page }

    internal fun onScreen(
        index: Int,
        area: Area,
    ): RectF? {
        val (left, top) =
            when {
                !scrolls -> (index - position) * width * direction to 0f
                axis == ScrollDirection.DOWN -> 0f to (strip.edge(index) ?: return null).toFloat()
                else -> (strip.edge(index) ?: return null).toFloat() to 0f
            }
        return RectF(left + area.x, top + area.y, left + area.x + area.width, top + area.y + area.height)
    }

    internal fun wayAt(
        x: Float,
        y: Float,
    ): Int {
        val share = if (scrolls) BORDER else CORNER
        val across = if (ahead > 0) x / width else 1 - x / width
        val (least, most) =
            when {
                !scrolls -> minOf(across, y / height) to maxOf(across, y / height)
                axis == ScrollDirection.DOWN -> (y / height).let { it to it }
                else -> across to across
            }
        return if (least > 1 - share) {
            1
        } else if (most < share) {
            -1
        } else {
            0
        }
    }

    internal fun push(
        forward: Boolean,
        section: UInt,
    ): Boolean {
        val next = target + if (forward) 1 else -1
        when {
            scrolls && !strip.canMove(forward) -> return false
            !scrolls && pages[next]?.section != section -> return false
            !scrolls -> turnTo(next)
            else -> {
                strip.drag((if (forward) PUSH else -PUSH) * density.toDouble())
                scrolled()
            }
        }
        return true
    }

    private fun spot(
        x: Float,
        y: Float,
    ) = if (scrolls) strip.spot(x, y) else Spot(target, x, y)

    private fun <T : Any> ask(
        question: (EpubReader) -> T?,
        answer: (T) -> Unit,
    ) = query(question) { found -> found?.let(answer) }

    internal fun <T : Any> query(
        question: (EpubReader) -> T?,
        answer: (T?) -> Unit,
    ) {
        val book = reader ?: return
        worker.execute {
            val found = runCatching { question(book) }.getOrNull()
            main.post { if (book === reader) answer(found) }
        }
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isScrollable = true
        val (more, less) =
            if (scrolls) {
                strip.canMove(forward = true) to strip.canMove(forward = false)
            } else {
                (target < last) to (target > first)
            }
        if (more) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
        if (less) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
    }

    override fun performAccessibilityAction(
        action: Int,
        arguments: Bundle?,
    ): Boolean {
        when (action) {
            AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> turn(forward = true)
            AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> turn(forward = false)
            else -> return super.performAccessibilityAction(action, arguments)
        }
        return true
    }
}
