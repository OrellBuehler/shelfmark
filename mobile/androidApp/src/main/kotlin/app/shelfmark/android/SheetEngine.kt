package app.shelfmark.android

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.toSize
import app.shelfmark.library.Marking
import app.shelfmark.library.Quote
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Look
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

private const val EDGE = 0.3f
private const val LARGEST = 6f
private val SPACES = Regex("\\s+")

private class Zoom(
    val scale: Float = 1f,
    val offset: Offset = Offset.Zero,
)

private class Here(
    val index: Int,
    val hit: Hit,
)

private class SheetEngine(
    private val open: SheetBook,
    val pager: PagerState,
    private val scope: CoroutineScope,
    look: Look,
) : Pages {
    private val sheets = open.sheets
    var look = look
        private set
    private var target = 0
    private var moving: Job? = null
    var zoom by mutableStateOf(Zoom())
        private set
    var moves by mutableStateOf(false)
    var spot by mutableStateOf<Here?>(null)
        private set
    override val chapters = open.chapters
    override val place get() = sheets.place(pager.currentPage)
    override val hasText get() = open.isText
    override val selected: Selected? = null

    override fun turn(forward: Boolean) {
        val from = if (moving?.isActive == true) target else pager.currentPage
        move(from + if (forward) 1 else -1, look.slide)
    }

    override fun goTo(place: Place) = goTo(place.totalProgression)

    override fun goTo(chapter: Chapter) = goTo(chapter.start ?: 0.0)

    override fun goTo(progress: Double) = move(sheets.index(progress), false)

    private fun move(
        to: Int,
        animated: Boolean,
    ) {
        target = to.coerceIn(0, sheets.count - 1)
        zoom = Zoom()
        moving?.cancel()
        moving = scope.launch { if (animated) pager.animateScrollToPage(target) else pager.scrollToPage(target) }
    }

    fun zoom(
        page: Size,
        window: Size,
        around: Offset,
        pan: Offset,
        by: Float,
    ) {
        val scale = (zoom.scale * by).coerceIn(1f, LARGEST)
        val offset = around + pan - (around - zoom.offset) * (scale / zoom.scale)
        zoom =
            Zoom(
                scale,
                Offset(
                    within(offset.x, page.width * scale, window.width, scale),
                    within(offset.y, page.height * scale, window.height, scale),
                ),
            )
    }

    private fun within(
        offset: Float,
        page: Float,
        window: Float,
        scale: Float,
    ): Float {
        val centered = (window - window * scale) / 2
        val room = ((page - window) / 2).coerceAtLeast(0f)
        return offset.coerceIn(centered - room, centered + room)
    }

    override fun search(text: String) =
        flow {
            val words = words(text)
            repeat(sheets.count) { index ->
                val hits = open.ask { search(index, words) }.orEmpty()
                val at = sheets.place(index).totalProgression
                val chapter = chapters.lastOrNull { (it.start ?: 0.0) <= at }?.title
                emit(hits.map { Found(chapter, it.snippet.before, it.snippet.text, it.snippet.after, at, Here(index, it)) })
            }
        }

    private fun words(text: String) = Regex(text.split(SPACES).joinToString("\\s+") { Regex.escape(it) }, RegexOption.IGNORE_CASE)

    suspend fun mark(quote: Quote) {
        if (quote.text.isBlank()) return
        val index = sheets.index(quote.place.totalProgression)
        val hits = open.ask { search(index, words(quote.text.trim())) }.orEmpty()
        spot =
            hits
                .maxByOrNull {
                    it.snippet.before
                        .commonSuffixWith(quote.before)
                        .length
                }?.let { Here(index, it) }
    }

    override fun show(found: Found) {
        val next = found.spot as Here
        spot = next
        move(next.index, false)
    }

    override fun clearFound() {
        spot = null
    }

    override fun clearSelection() {}

    override suspend fun pageEnd() = sheets.end(pager.currentPage)

    override fun isInLastSection() = pager.currentPage == sheets.count - 1

    override suspend fun draw(marks: List<Marking>) {}

    override fun leaves() =
        object : Leaves {
            override val filter = look.paper.filter().takeIf { open.isText }

            override suspend fun at(progress: Double?) = SheetLeaf(progress?.let(sheets::index) ?: pager.currentPage)
        }

    private inner class SheetLeaf(
        private val index: Int,
    ) : Leaf {
        override val key = "$index"
        override val place = sheets.place(index)

        override suspend fun beside(forward: Boolean) =
            (if (forward) index + 1 else index - 1).takeIf { it in 0..<sheets.count }?.let { SheetLeaf(it) }

        override suspend fun picture(size: IntSize) = open.picture(index, size)
    }

    override fun apply(look: Look) {
        this.look = look
    }
}

@Composable
fun SheetPages(
    open: SheetBook,
    place: Place?,
    look: Look,
    onEngine: (Pages) -> Unit,
    onPlace: (Place) -> Unit,
    onMiddleTap: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState(place?.let { open.sheets.index(it.totalProgression) } ?: 0) { open.sheets.count }
    val engine = remember { SheetEngine(open, pager, scope, look) }
    var window by remember { mutableStateOf(IntSize.Zero) }
    var page by remember { mutableStateOf(Size.Zero) }
    val filter = remember(look.paper) { look.paper.filter().takeIf { open.isText } }

    DisposableEffect(open) {
        onEngine(engine)
        onDispose { open.close() }
    }
    LaunchedEffect(engine) { open.at?.let { engine.mark(it) } }
    LaunchedEffect(pager) { snapshotFlow { pager.currentPage }.collect { onPlace(open.sheets.place(it)) } }
    HorizontalPager(
        state = pager,
        modifier =
            Modifier
                .fillMaxSize()
                .onSizeChanged { window = it }
                .pointerInput(engine) { zoomsWith(engine, page = { page }) }
                .pointerInput(engine) {
                    detectTapGestures {
                        when {
                            it.x < size.width * EDGE -> engine.turn(engine.look.edgesForward)
                            it.x > size.width * (1 - EDGE) -> engine.turn(true)
                            else -> onMiddleTap()
                        }
                    }
                },
        beyondViewportPageCount = 1,
        key = { it },
    ) { index ->
        val current = index == pager.currentPage
        SheetPage(open, index, window, filter, engine.takeIf { current }, onSize = { if (current) page = it })
    }
}

private suspend fun PointerInputScope.zoomsWith(
    engine: SheetEngine,
    page: () -> Size,
) = awaitEachGesture {
    awaitFirstDown(requireUnconsumed = false)
    var way = Offset.Zero
    var moves = false
    do {
        val event = awaitPointerEvent(PointerEventPass.Initial)
        val several = event.changes.count { it.pressed && it.previousPressed } > 1
        way += event.calculatePan()
        moves = moves || several || engine.zoom.scale > 1 && way.getDistance() > viewConfiguration.touchSlop
        if (moves) {
            val center = event.calculateCentroid(useCurrent = false)
            engine.moves = true
            if (center != Offset.Unspecified) engine.zoom(page(), size.toSize(), center, event.calculatePan(), event.calculateZoom())
            event.changes.forEach { it.consume() }
        }
    } while (event.changes.any { it.pressed })
    engine.moves = false
}

@Composable
private fun SheetPage(
    open: SheetBook,
    index: Int,
    window: IntSize,
    filter: ColorFilter?,
    engine: SheetEngine?,
    onSize: (Size) -> Unit,
) {
    var picture by remember { mutableStateOf<ImageBitmap?>(null) }
    var detail by remember { mutableStateOf<ImageBitmap?>(null) }
    val zoom = engine?.zoom ?: Zoom()
    val still = engine?.moves == false && zoom.scale > 1
    LaunchedEffect(open, window) { if (window.width > 0) picture = open.picture(index, window) }
    LaunchedEffect(picture, engine) { picture?.let { onSize(Size(it.width.toFloat(), it.height.toFloat())) } }
    LaunchedEffect(zoom, still, window) {
        detail = null
        val page = picture?.takeIf { still } ?: return@LaunchedEffect
        detail = open.ask { window.toBitmap().also { draw(index, it, page.area(window, zoom)) } }?.asImageBitmap()
    }
    val label = stringResource(R.string.page, index + 1)
    Canvas(Modifier.fillMaxSize().semantics { contentDescription = label }) {
        val page = picture ?: return@Canvas
        val area = page.area(window, zoom)
        val sharp = detail
        if (sharp == null) {
            drawImage(page, dstOffset = area.topLeft, dstSize = area.size, colorFilter = filter)
        } else {
            drawImage(sharp, colorFilter = filter)
        }
        engine?.spot?.takeIf { it.index == index }?.hit?.areas?.forEach {
            val corner = Offset(area.left + it.left * area.width, area.top + it.top * area.height)
            drawRect(Color(MARK), corner, Size(it.width * area.width, it.height * area.height))
        }
    }
}

private fun ImageBitmap.area(
    window: IntSize,
    zoom: Zoom,
): IntRect {
    val left = (window.width - width) / 2f * zoom.scale + zoom.offset.x
    val top = (window.height - height) / 2f * zoom.scale + zoom.offset.y
    return IntRect(
        IntOffset(left.roundToInt(), top.roundToInt()),
        IntSize((width * zoom.scale).roundToInt(), (height * zoom.scale).roundToInt()),
    )
}

private fun IntSize.toBitmap() = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)

suspend fun SheetBook.picture(
    index: Int,
    window: IntSize,
): ImageBitmap? =
    ask {
        val page = size(index)
        val scale = minOf(window.width / page.width, window.height / page.height)
        val size = IntSize((page.width * scale).roundToInt().coerceAtLeast(1), (page.height * scale).roundToInt().coerceAtLeast(1))
        size.toBitmap().also { draw(index, it, IntRect(IntOffset.Zero, size)) }.asImageBitmap()
    }

fun Paper.filter(): ColorFilter {
    val paper = Color(background)
    val dark = Color(ink)

    fun row(
        channel: Int,
        from: Float,
        to: Float,
    ) = FloatArray(5) {
        if (it == channel) {
            to - from
        } else if (it == 4) {
            from * 255
        } else {
            0f
        }
    }
    val rows = row(0, dark.red, paper.red) + row(1, dark.green, paper.green) + row(2, dark.blue, paper.blue)
    return ColorFilter.colorMatrix(ColorMatrix(rows + floatArrayOf(0f, 0f, 0f, 1f, 0f)))
}
