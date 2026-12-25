package app.shelfmark.android

import android.view.ActionMode
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.fragment.compose.AndroidFragment
import androidx.lifecycle.lifecycleScope
import app.shelfmark.library.Marking
import app.shelfmark.library.Note
import app.shelfmark.library.Quote
import app.shelfmark.library.Snippet
import app.shelfmark.library.chapterAt
import app.shelfmark.reader.Align
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Lines
import app.shelfmark.reader.Look
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.Typeface
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.readium.r2.navigator.DecorableNavigator
import org.readium.r2.navigator.Decoration
import org.readium.r2.navigator.HyperlinkNavigator
import org.readium.r2.navigator.Selection
import org.readium.r2.navigator.epub.EpubNavigatorFactory
import org.readium.r2.navigator.epub.EpubNavigatorFragment
import org.readium.r2.navigator.epub.EpubPreferences
import org.readium.r2.navigator.input.InputListener
import org.readium.r2.navigator.input.TapEvent
import org.readium.r2.navigator.preferences.Color
import org.readium.r2.navigator.preferences.FontFamily
import org.readium.r2.navigator.preferences.ReadingProgression
import org.readium.r2.navigator.preferences.TextAlign
import org.readium.r2.navigator.preferences.Theme
import org.readium.r2.shared.ExperimentalReadiumApi
import org.readium.r2.shared.publication.Link
import org.readium.r2.shared.publication.Locator
import org.readium.r2.shared.publication.Publication
import org.readium.r2.shared.publication.services.locateProgression
import org.readium.r2.shared.publication.services.positionsByReadingOrder
import org.readium.r2.shared.publication.services.search.search
import org.readium.r2.shared.util.AbsoluteUrl
import org.readium.r2.shared.util.Url
import kotlin.math.abs
import kotlin.math.sign

private const val EDGE = 0.3f
private const val TURN = 10_000L
private const val JUMP = 1_000L
const val MARK = 0x80F5B83D

@OptIn(ExperimentalReadiumApi::class)
class ReadiumEngine(
    private val publication: Publication,
    private val navigator: EpubNavigatorFragment,
    private var slide: Boolean,
    private val onMiddleTap: () -> Unit,
    private val onMark: (String) -> Unit,
) : Pages,
    InputListener,
    DecorableNavigator.Listener {
    private val links = publication.tableOfContents.flatMap { it.flatten(0) }
    override var chapters by mutableStateOf(links.map { (link, level) -> Chapter(link.title.orEmpty(), link.url().toString(), level) })
        private set
    override val place get() = navigator.currentLocator.value.toPlace()
    private var starts = emptyList<Pair<Url, Double>>()
    private var turns = 0
    private var heading = 0
    private var moving: Job? = null
    private var selecting: Job? = null
    private var selection: ActionMode? = null
    override var selected by mutableStateOf<Selected?>(null)
        private set
    val places: Flow<Place> = navigator.currentLocator.map { it.toPlace() }

    init {
        navigator.addInputListener(this)
        navigator.addDecorationListener("marks", this)
        navigator.lifecycleScope.launch {
            starts =
                publication.positionsByReadingOrder().mapNotNull { it.firstOrNull() }.map {
                    it.href.removeFragment() to (it.locations.totalProgression ?: 0.0)
                }
            val found = starts.toMap()
            chapters = chapters.zip(links) { chapter, (link) -> chapter.copy(start = found[link.url().removeFragment()]) }
        }
    }

    override fun turn(forward: Boolean) {
        val step = if (forward) 1 else -1
        if (step == -heading) moving?.cancel()
        turns += step
        if (moving?.isActive != true) move()
    }

    override fun goTo(place: Place) {
        publication.locator(place)?.let(::jump)
    }

    override fun goTo(chapter: Chapter) {
        links.getOrNull(chapters.indexOf(chapter))?.let { (link) -> publication.locatorFromLink(link) }?.let(::jump)
    }

    override fun goTo(progress: Double) {
        navigator.lifecycleScope.launch {
            publication.locateProgression(progress)?.let(::jump)
        }
    }

    override fun search(text: String) =
        flow {
            val results = publication.search(text) ?: return@flow
            try {
                while (true) {
                    val page = results.next().getOrNull() ?: break
                    emit(page.locators.map { it.toFound() })
                }
            } finally {
                results.close()
            }
        }

    override fun show(found: Found) {
        val locator = found.spot as Locator
        mark(listOf(Decoration("found", locator, Decoration.Style.Highlight(MARK.toInt()))))
        jump(locator)
    }

    override fun clearFound() = mark(emptyList())

    fun select(callback: ActionMode.Callback): ActionMode {
        val mode =
            SelectionMode(
                callback,
                onShow = { after ->
                    selecting?.cancel()
                    selecting =
                        navigator.lifecycleScope.launch {
                            delay(after)
                            selected = navigator.currentSelection()?.toSelected()
                        }
                },
                onHide = {
                    selecting?.cancel()
                    selected = null
                },
            )
        selection = mode
        return mode
    }

    private fun Selection.toSelected(): Selected? {
        val text = locator.text.highlight?.takeIf { it.isNotBlank() } ?: return null
        val here = locator.toPlace()
        val chapter = locator.title ?: chapters.chapterAt(here.totalProgression)?.title
        val quote = Quote(here, locator.text.before.orEmpty(), text, locator.text.after.orEmpty(), chapter)
        return Selected(quote, (rect?.centerY() ?: 0f) > navigator.publicationView.height / 2)
    }

    override fun clearSelection() {
        navigator.clearSelection()
        selection?.finish()
    }

    override suspend fun pageEnd(): Place {
        val share = navigator.evaluateJavascript("window.innerWidth / document.scrollingElement.scrollWidth")?.toDoubleOrNull()
        val here = place
        val end = (here.progression + (share ?: 0.0)).coerceAtMost(1.0)
        val index = starts.indexOfFirst { (href) -> href.toString() == here.href }
        val start = starts.getOrNull(index)?.second ?: return here.copy(progression = end)
        val next = starts.getOrNull(index + 1)?.second ?: 1.0
        return here.copy(progression = end, totalProgression = start + end * (next - start))
    }

    override fun isInLastSection() =
        publication.readingOrder
            .lastOrNull()
            ?.url()
            ?.toString() == place.href

    override suspend fun draw(marks: List<Marking>) {
        val decorations =
            marks.mapNotNull { mark ->
                val ink = mark.ink ?: return@mapNotNull null
                val text = Locator.Text(before = mark.before, highlight = mark.text, after = mark.after)
                val locator = mark.place?.let { publication.locator(it) }?.copy(text = text) ?: return@mapNotNull null
                Decoration(mark.id, locator, Decoration.Style.Highlight(ink.color.toInt()))
            }
        navigator.applyDecorations(decorations, "marks")
    }

    override fun onDecorationActivated(event: DecorableNavigator.OnActivatedEvent): Boolean {
        onMark(event.decoration.id)
        return true
    }

    private fun mark(decorations: List<Decoration>) {
        navigator.lifecycleScope.launch { navigator.applyDecorations(decorations, "found") }
    }

    private fun jump(to: Locator) {
        moving?.cancel()
        turns = 0
        heading = 0
        move(to)
    }

    private fun move(to: Locator? = null) {
        moving =
            navigator.lifecycleScope.launch {
                to?.let {
                    val near = it.href.removeFragment().isEquivalent(navigator.currentLocator.value.href)
                    arrives(if (near) JUMP else TURN) { navigator.go(it) }
                }
                while (turns != 0) {
                    heading = turns.sign
                    val animated = slide && abs(turns) == 1
                    turns -= heading
                    if (!arrives { if (heading > 0) navigator.goForward(animated) else navigator.goBackward(animated) }) turns = 0
                }
                heading = 0
            }
    }

    private suspend fun arrives(
        within: Long = TURN,
        go: () -> Unit,
    ): Boolean {
        val before = navigator.currentLocator.value
        go()
        return withTimeoutOrNull(within) { navigator.currentLocator.first { it != before } } != null
    }

    override fun apply(look: Look) {
        slide = look.slide
        navigator.submitPreferences(look.toPreferences())
    }

    override fun onTap(event: TapEvent): Boolean {
        val width = navigator.publicationView.width
        val forwardIsRight = navigator.overflow.value.readingProgression == ReadingProgression.LTR
        when {
            event.point.x < width * EDGE -> turn(!forwardIsRight)
            event.point.x > width * (1 - EDGE) -> turn(forwardIsRight)
            else -> onMiddleTap()
        }
        return true
    }
}

@OptIn(ExperimentalReadiumApi::class)
@Composable
fun ReadiumPages(
    activity: MainActivity,
    publication: Publication,
    place: Place?,
    look: Look,
    onEngine: (Pages) -> Unit,
    onPlace: (Place) -> Unit,
    onMiddleTap: () -> Unit,
    onMark: (String) -> Unit,
) {
    var engine by remember { mutableStateOf<ReadiumEngine?>(null) }
    var hit by remember { mutableStateOf<Hint?>(null) }
    DisposableEffect(publication) {
        activity.supportFragmentManager.fragmentFactory =
            EpubNavigatorFactory(publication).createFragmentFactory(
                initialLocator = place?.let { publication.locator(it) },
                initialPreferences = look.toPreferences(),
                listener = LinkListener { hit = it },
            )
        onDispose {
            activity.onSelecting = null
            publication.close()
        }
    }
    LaunchedEffect(engine) { engine?.places?.collect(onPlace) }
    AndroidFragment<EpubNavigatorFragment>(Modifier.fillMaxSize()) {
        ReadiumEngine(publication, it, look.slide, onMiddleTap, onMark).let { opened ->
            engine = opened
            activity.onSelecting = opened::select
            onEngine(opened)
        }
    }
    hit?.let { HintDialog(it, onDismiss = { hit = null }) }
}

@OptIn(ExperimentalReadiumApi::class)
private class LinkListener(
    private val onHint: (Hint) -> Unit,
) : EpubNavigatorFragment.Listener {
    override fun onExternalLinkActivated(url: AbsoluteUrl) = onHint(Hint(url.toString(), url.toString()))

    override fun shouldFollowInternalLink(
        link: Link,
        context: HyperlinkNavigator.LinkContext?,
    ): Boolean {
        val note = (context as? HyperlinkNavigator.FootnoteContext)?.noteContent?.let { Note(it).text }
        if (note.isNullOrEmpty()) return true
        onHint(Hint(note))
        return false
    }
}

private fun Publication.locator(place: Place): Locator? =
    Url(place.href)
        ?.let { linkWithHref(it) }
        ?.let { locatorFromLink(it) }
        ?.copyWithLocations(progression = place.progression, totalProgression = place.totalProgression)

@OptIn(ExperimentalReadiumApi::class)
private fun Look.toPreferences() =
    EpubPreferences(
        backgroundColor = Color(paper.background.toInt()),
        textColor = Color(paper.ink.toInt()),
        theme =
            when (paper) {
                Paper.Phone, Paper.Light -> Theme.LIGHT
                Paper.Sepia -> Theme.SEPIA
                Paper.Dark -> Theme.DARK
            },
        fontFamily =
            when (font) {
                Typeface.Book -> null
                Typeface.Serif -> FontFamily.SERIF
                Typeface.Sans -> FontFamily.SANS_SERIF
            },
        fontSize = size,
        lineHeight = lines.height,
        pageMargins = margins.points / 24.0,
        publisherStyles = lines == Lines.Book && align == Align.Book,
        textAlign =
            when (align) {
                Align.Book -> null
                Align.Left -> TextAlign.START
                Align.Justify -> TextAlign.JUSTIFY
            },
    )

private fun Locator.toPlace() = Place(href.toString(), locations.progression ?: 0.0, locations.totalProgression ?: 0.0)

private fun Locator.toFound() =
    Snippet(text.before.orEmpty(), text.highlight.orEmpty(), text.after.orEmpty()).let {
        Found(title, it.before, it.text, it.after, locations.totalProgression ?: 0.0, this)
    }

private fun Link.flatten(level: Int): List<Pair<Link, Int>> = listOf(this to level) + children.flatMap { it.flatten(level + 1) }
