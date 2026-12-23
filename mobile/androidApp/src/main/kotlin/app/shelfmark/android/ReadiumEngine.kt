package app.shelfmark.android

import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Look
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.ReaderEngine
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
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

private const val EDGE = 0.3f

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
    val places: Flow<Place> = navigator.currentLocator.map { it.toPlace() }

    init {
        navigator.addInputListener(this)
    }

    override fun turn(forward: Boolean) {
        if (forward) navigator.goForward(slide) else navigator.goBackward(slide)
    }

    override fun goTo(place: Place) {
        publication.locator(place)?.let { navigator.go(it) }
    }

    override fun goTo(chapter: Chapter) {
        links.getOrNull(chapters.indexOf(chapter))?.let { (link) -> navigator.go(link) }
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
