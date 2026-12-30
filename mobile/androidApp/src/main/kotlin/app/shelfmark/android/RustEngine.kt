package app.shelfmark.android

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.shelfmark.epub.ContentsEntry
import app.shelfmark.epub.EpubReader
import app.shelfmark.epub.Hit
import app.shelfmark.epub.Locator
import app.shelfmark.epub.Mark
import app.shelfmark.epub.Match
import app.shelfmark.epub.Page
import app.shelfmark.epub.PagesView
import app.shelfmark.epub.ReaderException
import app.shelfmark.epub.Screen
import app.shelfmark.epub.Scrolling
import app.shelfmark.epub.Selection
import app.shelfmark.epub.Style
import app.shelfmark.epub.TextRange
import app.shelfmark.library.Ink
import app.shelfmark.library.Marking
import app.shelfmark.library.Quote
import app.shelfmark.library.Snippet
import app.shelfmark.reader.Align
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Look
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.Theme
import app.shelfmark.reader.Typeface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val FONT_SIZE = 16
const val MARK = 0x80F5B83D
private const val FAINT = 0x99000000u
private const val MOST_STRIPS = 20

class RustEngine(
    private val reader: EpubReader,
    private val view: PagesView,
    private var look: Look,
    private var edges: PaddingValues,
    private val scope: CoroutineScope,
    private val onPlace: (Place) -> Unit,
    onMark: (String) -> Unit,
) : Pages {
    override var chapters by mutableStateOf(reader.contents().mapNotNull { it.toChapter() })
        private set
    override var place: Place? = null
        private set

    override val aloud = ReadAloud(view)
    private val ranges = HashMap<String, TextRange?>()
    private var drawn = emptyList<Pair<String, Mark>>()
    private var shown: Mark? = null
    private var page by mutableStateOf<Page?>(null)
    val tapped get() = view.tapped
    override var showsNote by mutableStateOf(false)
    private val sections = reader.info().sections
    override val isRightToLeft = reader.info().rightToLeft
    private var asking: Job? = null
    override var selected by mutableStateOf<Selected?>(null)
        private set

    init {
        view.slide = look.slide
        view.edgesForward = look.edgesForward
        view.onPage = { page, locator ->
            this.page = page
            locator.toPlace()?.let {
                place = it
                onPlace(it)
            }
        }
        view.onSelect = { selection ->
            asking?.cancel()
            if (selection == null) selected = null else asking = scope.launch { selected = ask { select(selection) } }
        }
        view.onMark = { index, _ -> drawn.getOrNull(index)?.let { (id) -> onMark(id) } ?: view.onTap() }
    }

    private fun select(selection: Selection): Selected? {
        val range = selection.range
        val old = drawn.filter { (_, mark) -> mark.range.overlaps(range) }
        val all = old.map { it.second.range } + range
        val quote = quote(range) ?: return null
        val whole = quote(TextRange(range.section, all.minOf { it.start }, all.maxOf { it.end })) ?: return null
        return Selected(quote, whole, old.map { it.first }, selection.areas.map { it.centerY() }.average() > view.height / 2)
    }

    private fun quote(range: TextRange): Quote? {
        val locator = reader.locator(range)
        val place = locator.toPlace() ?: return null
        return Quote(place, locator.textBefore.orEmpty(), locator.text.orEmpty(), locator.textAfter.orEmpty(), locator.title)
    }

    fun open(
        place: Place?,
        at: Quote?,
    ) {
        view.open(reader, look.toStyle(edges), at?.toLocator() ?: place?.toLocator())
        if (at == null || at.text.isBlank()) return
        scope.launch {
            shown = ask { reader.findLocator(at.toLocator()) }?.let { Mark(it, MARK.toUInt()) }
            paint()
        }
    }

    suspend fun measure() {
        ask { reader.measureContents() }?.let { found -> chapters = found.mapNotNull { it.toChapter() } }
    }

    override fun turn(forward: Boolean) = view.turn(forward)

    override fun goTo(place: Place) = view.goTo(place.toLocator())

    override fun goTo(chapter: Chapter) = view.goTo(chapter.href)

    override fun goTo(progress: Double) = view.goTo(Locator(null, totalProgress = progress))

    override fun search(text: String) =
        flow {
            for (section in reader.info().sections.indices) {
                emit(reader.search(section.toUInt(), text).map { found(it) })
            }
        }.catch { if (it !is ReaderException && it !is IllegalStateException) throw it }.flowOn(Dispatchers.Default)

    private fun found(match: Match): Found {
        val place = reader.locator(match.range)
        val snippet = Snippet(match.before, match.text, match.after)
        return Found(place.title, snippet.before, snippet.text, snippet.after, place.totalProgress ?: 0.0, Spot(match.range, place))
    }

    override fun show(found: Found) {
        val spot = found.spot as Spot
        shown = Mark(spot.range, MARK.toUInt())
        paint()
        view.goTo(spot.place)
    }

    override fun clearFound() {
        if (shown == null) return
        shown = null
        paint()
    }

    private fun paint() {
        val marks = drawn.map { it.second }
        view.marks = marks + listOfNotNull(shown?.takeIf { found -> marks.none { it.range == found.range } })
    }

    override fun clearSelection() = view.clearSelection()

    suspend fun draw(
        note: Hit.Note,
        screen: Screen,
        style: Style,
    ) = ask {
        val alone = reader.openNote(note.range, screen, style)
        val pages = generateSequence(alone?.firstPage()) { alone?.nextPage(it) }
        DrawnNote(alone, pages.take(MOST_STRIPS).map { it to alone!!.render(it, emptyList()).toPicture(it.width.toInt()) }.toList())
    } ?: DrawnNote(null, emptyList())

    fun isOpen(to: Page) = page?.let { it.section == to.section && (to.start == it.start || to.start in it.start..<it.end) } == true

    fun goTo(to: Page) {
        scope.launch { ask { reader.locator(TextRange(to.section, to.start, to.start)) }?.let(view::goTo) }
    }

    override fun leaves(): Leaves {
        val scrolls = reader.scrolling() != Scrolling.NO
        val screen = Screen(view.width.toUInt(), view.height.toUInt(), view.resources.displayMetrics.density)
        return RustLeaves(if (scrolls) reader.another(screen, look.toStyle(edges).copy(scroll = false)) else reader)
    }

    private inner class RustLeaves(
        private val pages: EpubReader,
    ) : Leaves {
        override val isRightToLeft = this@RustEngine.isRightToLeft

        override suspend fun at(progress: Double?) =
            ask {
                when {
                    progress != null -> pages.openLocator(Locator(null, totalProgress = progress))
                    pages === reader -> page
                    else -> place?.let { pages.openLocator(it.toLocator()) }
                }?.let(::leaf)
            }

        private fun leaf(page: Page) =
            pages.spread(page).first().let { first ->
                pages.locator(TextRange(first.section, first.start, first.start)).toPlace()?.let { RustLeaf(first, it) }
            }

        private inner class RustLeaf(
            private val page: Page,
            override val place: Place,
        ) : Leaf {
            override val key = "${page.section}/${page.index}"

            override suspend fun beside(forward: Boolean): Leaf? =
                ask { (if (forward) pages.nextPage(page) else pages.previousPage(page))?.let(::leaf) }

            override suspend fun picture(size: IntSize) =
                ask {
                    val width = minOf(size.width.toUInt(), page.width)
                    pages.preview(page, view.marks, width).toPicture(width.toInt())
                }
        }

        override fun close() {
            if (pages !== reader) pages.close()
        }
    }

    override suspend fun pageEnd() = ask { page?.let { reader.locator(TextRange(it.section, it.end, it.end)).toPlace() } }

    override fun isFixed() = page?.let { sections[it.section.toInt()].fixed } ?: true

    override fun isInLastSection() = page?.section?.toInt() == sections.lastIndex

    override suspend fun draw(marks: List<Marking>) {
        val fresh = marks.filter { !it.isBookmark && it.id !in ranges }
        ranges += fresh.associate { mark -> mark.id to ask { find(mark) } }
        drawn = marks.mapNotNull { mark -> ranges[mark.id]?.let { mark.id to Mark(it, (mark.ink ?: Ink.Yellow).color.toUInt() - FAINT) } }
        paint()
    }

    private fun find(mark: Marking) =
        mark.place?.let { reader.findLocator(Quote(it, mark.before, mark.text, mark.after, mark.chapter).toLocator()) }

    private suspend fun <T : Any> ask(question: () -> T?): T? =
        withContext(Dispatchers.Default) {
            try {
                question()
            } catch (_: ReaderException) {
                null
            } catch (_: IllegalStateException) {
                null
            }
        }

    override fun apply(look: Look) {
        this.look = look
        view.slide = look.slide
        view.edgesForward = look.edgesForward
        view.restyle(look.toStyle(edges))
    }

    fun apply(edges: PaddingValues) {
        if (edges == this.edges) return
        this.edges = edges
        apply(look)
    }
}

@Composable
fun TextPages(
    open: TextBook,
    place: Place?,
    look: Look,
    onEngine: (Pages) -> Unit,
    onPlace: (Place) -> Unit,
    onMiddleTap: () -> Unit,
    onPull: () -> Unit,
    onMark: (String) -> Unit,
    onJump: () -> Unit,
) {
    val edges = pageEdges()
    val scope = rememberCoroutineScope()
    var engine by remember { mutableStateOf<RustEngine?>(null) }
    var hit by remember { mutableStateOf<Hit?>(null) }

    LaunchedEffect(engine) { engine?.measure() }
    AndroidView(
        factory = { context ->
            val view = PagesView(context)
            view.onTap = onMiddleTap
            view.onPull = onPull
            view.onHit = { hit = it }
            RustEngine(open.reader, view, look, edges, scope, onPlace, onMark).also {
                it.open(place, open.at)
                engine = it
                onEngine(it)
            }
            view
        },
        modifier = Modifier.fillMaxSize(),
        onRelease = {
            it.close()
            open.reader.close()
        },
        update = { engine?.apply(edges) },
    )
    when (val found = hit) {
        is Hit.Note -> {
            val pages = engine ?: return
            val close = { hit = null }
            val open = { page: Page ->
                close()
                if (!pages.isOpen(page)) {
                    onJump()
                    pages.goTo(page)
                }
            }
            BackHandler(onBack = close)
            DisposableEffect(Unit) {
                pages.showsNote = true
                onDispose { pages.showsNote = false }
            }
            NoteWindow(
                engine = pages,
                note = found,
                look = look,
                onHit = { next ->
                    if (next is Hit.Page) {
                        open(next.page)
                    } else if (next is Hit.Note || next is Hit.Web) {
                        hit = next
                    }
                },
                onPage = open,
                onDismiss = close,
            )
        }
        is Hit.Web -> HintDialog(Hint(found.url, found.url), onDismiss = { hit = null })
        else -> {}
    }
}

private class Spot(
    val range: TextRange,
    val place: Locator,
)

class Hint(
    val text: String,
    val link: String? = null,
)

@Composable
fun HintDialog(
    hint: Hint,
    onDismiss: () -> Unit,
) {
    val browser = LocalUriHandler.current
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onDismiss) { Text(stringResource(R.string.close)) } },
        dismissButton = {
            if (hint.link != null) {
                TextButton({
                    runCatching { browser.openUri(hint.link) }
                    onDismiss()
                }) { Text(stringResource(R.string.open_link)) }
            }
        },
        text = { Text(hint.text, Modifier.verticalScroll(rememberScrollState())) },
    )
}

fun Look.toStyle(edges: PaddingValues = PaddingValues()): Style {
    val sides = maxOf(edges.calculateLeftPadding(LayoutDirection.Ltr), edges.calculateRightPadding(LayoutDirection.Ltr)) + margins.points.dp
    return Style(
        fontSize = (FONT_SIZE * size).toFloat(),
        fontFamily =
            when (font) {
                Typeface.Book -> null
                Typeface.Serif -> "serif"
                Typeface.Sans -> "sans-serif"
            },
        lineHeight = lines.height?.toFloat(),
        letterSpacing = letters.letters.toFloat(),
        wordSpacing = words.words.toFloat(),
        paragraphSpacing = paragraphs.gap?.toFloat(),
        justify = if (align == Align.Book) null else align == Align.Justify,
        hyphenate = hyphenate,
        marginTop = (edges.calculateTopPadding() + 16.dp).value,
        marginRight = sides.value,
        marginBottom = bottom(edges),
        marginLeft = sides.value,
        background = paper.background.toUInt(),
        ink = paper.ink.toUInt(),
        link =
            Theme.Spruce
                .let { if (paper.isDark) it.dark else it.light }
                .accent
                .toUInt(),
        bookColors = paper == Paper.Light,
        scroll = if (scroll) true else null,
    )
}

fun Look.bottom(edges: PaddingValues) = bottom(edges.calculateBottomPadding().value.toDouble()).toFloat()

private fun TextRange.overlaps(other: TextRange) = section == other.section && start < other.end && end > other.start

private fun ContentsEntry.toChapter() = href?.let { Chapter(title, it, level.toInt(), progress) }

private fun Locator.toPlace() = href?.let { Place(Uri.encode(it, "/"), progress ?: 0.0, totalProgress ?: 0.0) }

private fun Quote.toLocator() = place.toLocator().copy(textBefore = before, text = text, textAfter = after)

private fun Place.toLocator() = Locator(href, progress = progression, totalProgress = totalProgression)
