package app.shelfmark.library

private const val LEAD = 60
private val breaks = Regex("""<br\s*/?>|</(p|div|li|h\d|blockquote)>|\n\s*\n""", RegexOption.IGNORE_CASE)
private val tags = Regex("<[^>]*>")
private val entities = Regex("&(#x?[0-9a-fA-F]+|[a-zA-Z]+);")
private val spaces = Regex("""[ \t\r\n\u00A0]+""")
private val names =
    mapOf(
        "amp" to "&",
        "lt" to "<",
        "gt" to ">",
        "quot" to "\"",
        "apos" to "'",
        "nbsp" to " ",
        "ndash" to "–",
        "mdash" to "—",
        "hellip" to "…",
    )

internal fun String.flat() = replace(spaces, " ").trim()

internal fun String.withoutTags(): String =
    split(breaks)
        .map { part ->
            part
                .replace(tags, "")
                .replace(entities) { it.groupValues[1].character() ?: it.value }
                .flat()
        }.filter { it.isNotEmpty() }
        .joinToString("\n\n")

class Snippet(
    before: String,
    text: String,
    after: String,
) {
    val before =
        before.replace(spaces, " ").trimStart().let {
            if (it.length > LEAD) "…" + it.takeLast(LEAD).substringAfter(' ') else it
        }
    val text = text.replace(spaces, " ")
    val after = after.replace(spaces, " ")
}

class Note(
    html: String,
) {
    val text = html.withoutTags()
}

private fun String.character(): String? {
    if (!startsWith('#')) return names[this]
    val code = if (startsWith("#x", ignoreCase = true)) drop(2).toIntOrNull(16) else drop(1).toIntOrNull()
    return code?.takeIf { it in 1..0xFFFF }?.toChar()?.toString()
}

internal fun String.toAddress(): String {
    val typed = trim().trimEnd('/')
    return if ("://" in typed) typed else "https://$typed"
}
