package app.shelfmark.epub

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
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
private const val LINK_SLOP = 8f

private class Sheet(
    val page: Page,
    val place: Locator,
    val bitmap: Bitmap,
    val links: List<Area>,
    val text: String,
)

private class Loaded(
    val pages: Map<Int, Page>,
    val index: Int,
    val sheet: Sheet?,
)

class PagesView(
    context: Context,
) : View(context) {
    var slide = true
    var onPage: (Page, Locator) -> Unit = { _, _ -> }
    var onTap: () -> Unit = {}
    var onHit: (Hit) -> Unit = {}
    var onWord: (TextRange) -> Unit = {}
    var onError: (Exception) -> Unit = {}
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
    private var pressed = false
    private val hold = Runnable { longPress() }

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

    fun goTo(place: Locator) = startOver { it.openLocator(place) }

    fun goTo(href: String) = startOver { it.openHref(href) }

    fun turn(forward: Boolean) {
        val next = (target + if (forward) 1 else -1).coerceIn(first, last)
        if (next == target) return
        target = next
        moved()
        if (slide) glide() else jumpToTarget()
    }

    fun close() {
        generation++
        worker.shutdown()
        reader = null
    }

    private fun startOver(moveTo: ((EpubReader) -> Page?)?) {
        if (moveTo != null) anchor = moveTo
        generation++
        fresh = true
        loading = false
        load()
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
            if (fresh) {
                0
            } else {
                listOf(0, 1, -1, 2).map { target + it }.firstOrNull { it in first..last && it !in sheets } ?: return
            }
        val screen = Screen(width.toUInt(), height.toUInt(), density)
        val bitmap = spare.removeFirstOrNull()?.takeIf { it.width == width && it.height == height }
        val restart = fresh
        val marks = marks
        val speaks = (context.getSystemService(AccessibilityManager::class.java)).isEnabled
        loading = true
        worker.execute {
            val result =
                runCatching {
                    if (restart) {
                        book.setScreen(screen)
                        book.setStyle(look)
                    }
                    val found = known.toMutableMap()
                    if (restart) found[0] = anchor(book) ?: book.firstPage()
                    val page = find(book, found, index)
                    val sheet = page?.let { draw(book, it, marks, screen, bitmap, speaks) }
                    Loaded(found, index, sheet)
                }
            main.post { finish(current, result) }
        }
    }

    private fun find(
        book: EpubReader,
        found: MutableMap<Int, Page>,
        index: Int,
    ): Page? {
        var at = found.keys.minBy { abs(it - index) }
        while (at != index) {
            val page = found.getValue(at)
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
        screen: Screen,
        reuse: Bitmap?,
        speaks: Boolean,
    ): Sheet {
        val (width, height) = screen.width.toInt() to screen.height.toInt()
        val size = width * height * 4
        val buffer = pixels?.takeIf { it.capacity() == size } ?: ByteBuffer.allocateDirect(size).also { pixels = it }
        val address = Pointer.nativeValue(Native.getDirectBufferPointer(buffer))
        book.renderInto(page, marks, address.toULong(), size.toULong())
        buffer.rewind()
        val bitmap = reuse ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(buffer)
        bitmap.setHasAlpha(false)
        bitmap.prepareToDraw()
        return Sheet(
            page = page,
            place = book.locator(TextRange(page.section, page.start, page.start)),
            bitmap = bitmap,
            links = book.links(page),
            text = if (speaks) book.spread(page).joinToString("\n") { book.text(TextRange(it.section, it.start, it.end)) } else "",
        )
    }

    private fun finish(
        from: Int,
        result: Result<Loaded>,
    ) {
        if (from != generation) return
        loading = false
        val loaded =
            result.getOrElse {
                onError(it as? Exception ?: throw it)
                return
            }
        if (fresh) {
            fresh = false
            drop { true }
            first = Int.MIN_VALUE
            last = Int.MAX_VALUE
            position = 0f
            velocity = 0f
            target = 0
            reported = null
        }
        pages = loaded.pages.toMutableMap()
        if (loaded.sheet != null) {
            sheets[loaded.index] = loaded.sheet
        } else if (loaded.index > 0) {
            last = loaded.pages.keys.max()
        } else {
            first = loaded.pages.keys.min()
        }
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

    private fun drop(unwanted: (Int) -> Boolean) {
        sheets.keys.filter(unwanted).forEach { index ->
            sheets.remove(index)?.let { spare.addLast(it.bitmap) }
        }
        while (spare.size > 2) spare.removeFirst()
    }

    private fun jumpToTarget() {
        position = target.toFloat()
        velocity = 0f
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
        val left = floor(position).toInt()
        for (index in left..left + 1) {
            val sheet = sheets[index] ?: continue
            canvas.drawBitmap(sheet.bitmap, ((index - position) * width * direction).roundToInt().toFloat(), 0f, null)
        }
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
                pressed = true
                main.postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
            }

            MotionEvent.ACTION_MOVE -> drag(event)

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val tapped = pressed && event.actionMasked == MotionEvent.ACTION_UP
                pressed = false
                main.removeCallbacks(hold)
                when {
                    dragFrom != null -> release(tracker)
                    tapped -> tap(event.x, event.y)
                }
                tracker.recycle()
                this.tracker = null
            }
        }
        return true
    }

    private fun drag(event: MotionEvent) {
        val (x, y) = event.x - downX to event.y - downY
        if (dragFrom == null && pressed && (abs(x) > touchSlop || abs(y) > touchSlop)) {
            pressed = false
            if (abs(x) > abs(y)) {
                dragFrom = position
                dragX = event.x
                parent?.requestDisallowInterceptTouchEvent(true)
            }
        }
        val from = dragFrom ?: return
        val back = minOf(from, (target - 1).coerceAtLeast(first).toFloat())
        val forth = maxOf(from, (target + 1).coerceAtMost(last).toFloat())
        position = (from - (event.x - dragX) / width * direction).coerceIn(back, forth)
        invalidate()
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
        moved()
        glide()
    }

    private fun tap(
        x: Float,
        y: Float,
    ) {
        val slop = LINK_SLOP * density
        val sheet = sheets[target]
        val linked =
            sheet?.links.orEmpty().any {
                x > it.x - slop && x < it.x + it.width + slop && y > it.y - slop && y < it.y + it.height + slop
            }
        when {
            sheet != null && linked -> {
                ask({ it.hit(sheet.page, x, y) }) { hit ->
                    if (hit is Hit.Page) startOver { hit.page } else onHit(hit)
                }
            }

            x < width * EDGE -> turn(forward = direction < 0)

            x > width * (1 - EDGE) -> turn(forward = direction > 0)

            else -> onTap()
        }
    }

    private fun longPress() {
        if (!pressed || dragFrom != null) return
        pressed = false
        val page = sheets[target]?.page ?: return
        val (x, y) = downX to downY
        ask({ it.word(page, x, y) }, onWord)
    }

    private fun <T : Any> ask(
        question: (EpubReader) -> T?,
        answer: (T) -> Unit,
    ) {
        val book = reader ?: return
        worker.execute {
            val found = runCatching { question(book) }.getOrNull() ?: return@execute
            main.post { answer(found) }
        }
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isScrollable = true
        if (target < last) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
        if (target > first) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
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
