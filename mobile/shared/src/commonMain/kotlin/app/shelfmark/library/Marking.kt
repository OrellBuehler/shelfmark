package app.shelfmark.library

import app.shelfmark.reader.Place

private const val CLOSE = 0.000001

enum class Ink(
    val color: Long,
) {
    Yellow(0xFFF2C94C),
    Green(0xFF6FCF97),
    Blue(0xFF56A4F5),
    Pink(0xFFF27CA5),
    Purple(0xFFB58CF0),
    ;

    internal val sent = name.lowercase()

    internal companion object {
        fun of(sent: String?) = entries.find { it.sent == sent } ?: Yellow
    }
}

data class Marking(
    val id: String,
    val book: Long,
    val place: Place?,
    val before: String,
    val text: String,
    val after: String,
    val ink: Ink?,
    val note: String?,
    val chapter: String?,
    val created: String,
) {
    val isBookmark get() = ink == null
}

class Quote(
    val place: Place,
    val before: String,
    val text: String,
    val after: String,
    val chapter: String?,
)

fun signed(
    text: String,
    title: String,
    authors: List<String>,
) = "“${text.trim()}”\n\n${(listOf(title) + authors).joinToString()}"

fun List<Marking>.bookmark(
    place: Place,
    end: Double,
): Marking? =
    find { mark ->
        val at = mark.place?.takeIf { mark.isBookmark && it.href == place.href }?.progression ?: return@find false
        at >= place.progression - CLOSE && (at < end - CLOSE || end >= 1)
    }

fun List<Marking>.toMarkdown(
    title: String,
    authors: List<String>,
): String =
    buildString {
        appendLine("# $title")
        if (authors.isNotEmpty()) append('\n').appendLine(authors.joinToString())
        var chapter: String? = null
        for (mark in this@toMarkdown.filter { !it.isBookmark || !it.note.isNullOrBlank() }) {
            if (mark.chapter != null && mark.chapter != chapter) append('\n').appendLine("## ${mark.chapter}")
            chapter = mark.chapter ?: chapter
            if (mark.text.isNotBlank()) append('\n').appendLine(mark.text.lines().joinToString("\n") { "> ${it.trim()}".trimEnd() })
            if (!mark.note.isNullOrBlank()) append('\n').appendLine(mark.note.trim())
        }
    }
