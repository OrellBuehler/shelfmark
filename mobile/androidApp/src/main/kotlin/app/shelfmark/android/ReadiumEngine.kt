package app.shelfmark.android

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.fragment.app.FragmentActivity
import androidx.fragment.compose.AndroidFragment
import androidx.lifecycle.lifecycleScope
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Look
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.ReaderEngine
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.readium.r2.navigator.epub.EpubNavigatorFactory
import org.readium.r2.navigator.epub.EpubNavigatorFragment
import org.readium.r2.navigator.epub.EpubPreferences
import org.readium.r2.navigator.input.InputListener
import org.readium.r2.navigator.input.TapEvent
import org.readium.r2.navigator.preferences.Color
import org.readium.r2.navigator.preferences.FontFamily
import org.readium.r2.navigator.preferences.ReadingProgression
import org.readium.r2.navigator.preferences.Theme
import org.readium.r2.shared.ExperimentalReadiumApi
import org.readium.r2.shared.publication.Link
import org.readium.r2.shared.publication.Locator
import org.readium.r2.shared.publication.Publication
import org.readium.r2.shared.util.Url
import kotlin.math.abs
import kotlin.math.sign

private const val EDGE = 0.3f
private const val TURN = 10_000L

@OptIn(ExperimentalReadiumApi::class)
class ReadiumEngine(
    private val publication: Publication,
    private val navigator: EpubNavigatorFragment,
    private var slide: Boolean,
    private val onMiddleTap: () -> Unit,
) : ReaderEngine,
    InputListener {
    private val links = publication.tableOfContents.flatMap { it.flatten(0) }
    override val chapters = links.map { (link, level) -> Chapter(link.title.orEmpty(), link.url().toString(), level) }
    override val place get() = navigator.currentLocator.value.toPlace()
    private var turns = 0
    private var heading = 0
    private var moving: Job? = null
    val places: Flow<Place> = navigator.currentLocator.map { it.toPlace() }

    init {
        navigator.addInputListener(this)
    }

    override fun turn(forward: Boolean) {
        val step = if (forward) 1 else -1
        if (step == -heading) moving?.cancel()
        turns += step
        if (moving?.isActive != true) move()
    }

    override fun goTo(place: Place) {
        publication.locator(place)?.let { jump { navigator.go(it) } }
    }

    override fun goTo(chapter: Chapter) {
        links.getOrNull(chapters.indexOf(chapter))?.let { (link) -> jump { navigator.go(link) } }
    }

    private fun jump(go: () -> Unit) {
        moving?.cancel()
        turns = 0
        heading = 0
        move(go)
    }

    private fun move(jump: (() -> Unit)? = null) {
        moving =
            navigator.lifecycleScope.launch {
                jump?.let { arrives(it) }
                while (turns != 0) {
                    heading = turns.sign
                    val animated = slide && abs(turns) == 1
                    turns -= heading
                    if (!arrives { if (heading > 0) navigator.goForward(animated) else navigator.goBackward(animated) }) turns = 0
                }
                heading = 0
            }
    }

    private suspend fun arrives(go: () -> Unit): Boolean {
        val before = navigator.currentLocator.value
        go()
        return withTimeoutOrNull(TURN) { navigator.currentLocator.first { it != before } } != null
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
    activity: FragmentActivity,
    publication: Publication,
    place: Place?,
    look: Look,
    onEngine: (ReaderEngine) -> Unit,
    onPlace: (Place) -> Unit,
    onMiddleTap: () -> Unit,
) {
    var engine by remember { mutableStateOf<ReadiumEngine?>(null) }
    DisposableEffect(publication) {
        activity.supportFragmentManager.fragmentFactory =
            EpubNavigatorFactory(publication).createFragmentFactory(
                initialLocator = place?.let { publication.locator(it) },
                initialPreferences = look.toPreferences(),
            )
        onDispose { publication.close() }
    }
    LaunchedEffect(engine) { engine?.places?.collect(onPlace) }
    AndroidFragment<EpubNavigatorFragment>(Modifier.fillMaxSize()) {
        ReadiumEngine(publication, it, look.slide, onMiddleTap).let { opened ->
            engine = opened
            onEngine(opened)
        }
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
                Paper.Light -> Theme.LIGHT
                Paper.Sepia -> Theme.SEPIA
                Paper.Dark -> Theme.DARK
            },
        fontFamily = if (serif) FontFamily.SERIF else FontFamily.SANS_SERIF,
        fontSize = size,
    )

private fun Locator.toPlace() = Place(href.toString(), locations.progression ?: 0.0, locations.totalProgression ?: 0.0)

private fun Link.flatten(level: Int): List<Pair<Link, Int>> = listOf(this to level) + children.flatMap { it.flatten(level + 1) }
