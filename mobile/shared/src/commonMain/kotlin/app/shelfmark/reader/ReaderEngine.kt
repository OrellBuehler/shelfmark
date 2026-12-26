package app.shelfmark.reader

import kotlinx.serialization.Serializable
import kotlin.math.roundToInt

private const val STEP = 0.1
private const val MIN = 0.6
private const val MAX = 2.5
private const val GAP = 16.0
private const val FOOTER = 40.0

@Serializable
data class Place(
    val href: String,
    val progression: Double,
    val totalProgression: Double,
)

data class Chapter(
    val title: String,
    val href: String,
    val level: Int,
    val start: Double? = null,
)

enum class Paper(
    val background: Long,
    val ink: Long,
) {
    Phone(0xFFFCFEFD, 0xFF111E18),
    Light(0xFFFCFEFD, 0xFF111E18),
    Sepia(0xFFF6ECD9, 0xFF3B2F20),
    Dark(0xFF111916, 0xFFEBF2EF),
    Black(0xFF000000, 0xFFC8CCCA),
    ;

    val isDark get() = this == Dark || this == Black
}

enum class Typeface { Book, Serif, Sans }

enum class Lines(
    val height: Double?,
) {
    Book(null),
    Close(1.3),
    Medium(1.5),
    Wide(1.8),
}

enum class Paragraphs(
    val gap: Double?,
) {
    Book(null),
    Joined(0.0),
    Small(0.4),
    Large(0.8),
}

enum class Spacing(
    val letters: Double,
    val words: Double,
) {
    Normal(0.0, 0.0),
    Wide(0.05, 0.18),
    Wider(0.1, 0.35),
}

enum class Margins(
    val points: Int,
) {
    Narrow(12),
    Medium(24),
    Wide(40),
}

enum class Align { Book, Left, Justify }

enum class Footer { Off, Page, Chapter, Book }

@Serializable
data class Night(
    val from: Int = 22 * 60,
    val to: Int = 7 * 60,
) {
    fun covers(minute: Int) = if (from <= to) minute in from until to else minute >= from || minute < to
}

@Serializable
data class Look(
    val size: Double = 1.0,
    val paper: Paper = Paper.Phone,
    val night: Night? = null,
    val font: Typeface = Typeface.Serif,
    val lines: Lines = Lines.Book,
    val margins: Margins = Margins.Medium,
    val align: Align = Align.Book,
    val slide: Boolean = true,
    val edgesForward: Boolean = false,
    val scroll: Boolean = false,
    val hyphenate: Boolean = true,
    val footer: Footer = Footer.Off,
    val volumeKeys: Boolean = false,
    val paragraphs: Paragraphs = Paragraphs.Book,
    val letters: Spacing = Spacing.Normal,
    val words: Spacing = Spacing.Normal,
) {
    fun larger() = copy(size = (size + STEP).rounded().coerceAtMost(MAX))

    fun smaller() = copy(size = (size - STEP).rounded().coerceAtLeast(MIN))

    fun during(night: Night?) = copy(night = night)

    fun bottom(edge: Double) = maxOf(edge + GAP, if (footer == Footer.Off) 0.0 else FOOTER)

    fun shown(
        dark: Boolean,
        minute: Int,
    ): Look {
        if (paper != Paper.Phone) return this
        return copy(paper = if (night?.covers(minute) ?: dark) Paper.Dark else Paper.Light)
    }
}

private fun Double.rounded() = (this * 10).roundToInt() / 10.0

interface ReaderEngine {
    val chapters: List<Chapter>
    val place: Place?

    fun turn(forward: Boolean)

    fun goTo(place: Place)

    fun goTo(chapter: Chapter)

    fun goTo(progress: Double)

    fun apply(look: Look)
}
