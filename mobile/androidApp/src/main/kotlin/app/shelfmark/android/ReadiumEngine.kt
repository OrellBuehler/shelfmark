package app.shelfmark.android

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
private const val TURN = 2_000L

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
    private var moving: Job? = null
    val places: Flow<Place> = navigator.currentLocator.map { it.toPlace() }

    init {
        navigator.addInputListener(this)
    }

    override fun turn(forward: Boolean) {
        turns += if (forward) 1 else -1
        if (moving?.isActive == true) return
        moving =
            navigator.lifecycleScope.launch {
                while (turns != 0) {
                    val step = turns.sign
                    val before = navigator.currentLocator.value
                    val animated = slide && abs(turns) == 1
                    turns -= step
                    if (step > 0) navigator.goForward(animated) else navigator.goBackward(animated)
                    withTimeoutOrNull(TURN) { navigator.currentLocator.first { it != before } } ?: run { turns = 0 }
                }
            }
    }

    override fun goTo(place: Place) {
        stop()
        publication.locator(place)?.let { navigator.go(it) }
    }

    override fun goTo(chapter: Chapter) {
        stop()
        links.getOrNull(chapters.indexOf(chapter))?.let { (link) -> navigator.go(link) }
    }

    private fun stop() {
        moving?.cancel()
        turns = 0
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

fun Publication.locator(place: Place): Locator? =
    Url(place.href)
        ?.let { linkWithHref(it) }
        ?.let { locatorFromLink(it) }
        ?.copyWithLocations(progression = place.progression, totalProgression = place.totalProgression)

@OptIn(ExperimentalReadiumApi::class)
fun Look.toPreferences() =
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
