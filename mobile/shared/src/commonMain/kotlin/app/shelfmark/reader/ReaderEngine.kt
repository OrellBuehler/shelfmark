package app.shelfmark.reader

import kotlinx.serialization.Serializable

private const val STEP = 0.1
private const val MIN = 0.6
private const val MAX = 2.5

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
)

enum class Paper(
    val background: Long,
    val ink: Long,
) {
    Light(0xFFFCFEFD, 0xFF111E18),
    Sepia(0xFFF6ECD9, 0xFF3B2F20),
    Dark(0xFF111916, 0xFFEBF2EF),
}

enum class Engine { Readium, Rust }

@Serializable
data class Look(
    val size: Double = 1.0,
    val paper: Paper = Paper.Light,
    val serif: Boolean = true,
    val slide: Boolean = true,
    val engine: Engine = Engine.Readium,
) {
    fun larger() = copy(size = (size + STEP).coerceAtMost(MAX))

    fun smaller() = copy(size = (size - STEP).coerceAtLeast(MIN))
}

interface ReaderEngine {
    val chapters: List<Chapter>
    val place: Place?

    fun turn(forward: Boolean)

    fun goTo(place: Place)

    fun goTo(chapter: Chapter)

    fun apply(look: Look)
}
