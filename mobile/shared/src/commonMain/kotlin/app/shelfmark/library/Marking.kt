package app.shelfmark.library

import app.shelfmark.reader.Place
import io.ktor.http.encodeURLParameter

private const val CLOSE = 0.000001
private const val LONGEST = 200
private val wikis =
    mapOf(
        "eng" to "en",
        "deu" to "de",
        "gsw" to "als",
        "fra" to "fr",
        "ita" to "it",
        "roh" to "rm",
        "spa" to "es",
        "por" to "pt",
        "nld" to "nl",
        "dan" to "da",
        "swe" to "sv",
        "nor" to "no",
        "pol" to "pl",
        "rus" to "ru",
        "jpn" to "ja",
        "zho" to "zh",
    )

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
    val position get() = if (book < 0) place?.href?.toLongOrNull() else null
    val title get() = text.ifBlank { chapter ?: "Bookmark" }
    val quote get() = place?.let { Quote(it, before, text, after, chapter) }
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

fun wikipedia(
    text: String,
    languages: List<String>,
): String {
    val language = languages.firstNotNullOfOrNull { wikis[it] ?: it.takeIf { it.length == 2 } } ?: "en"
    return "https://$language.wikipedia.org/w/index.php?search=${text.trim().take(LONGEST).encodeURLParameter()}"
}

fun List<Marking>.bookmark(
    place: Place,
    end: Double,
): Marking? =
    find { mark ->
        val at = mark.place?.takeIf { mark.isBookmark && it.href == place.href }?.progression ?: return@find false
        at >= place.progression - CLOSE && (at < maxOf(end, place.progression + 2 * CLOSE) - CLOSE || end >= 1)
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
