package app.shelfmark.reader

import kotlin.math.roundToInt

private val PICTURES = setOf("jpg", "jpeg", "png", "gif", "bmp", "webp", "avif")
private val PARTS = Regex("\\d+|\\D+")

class Sheets(
    val count: Int,
) {
    fun place(index: Int) = Place("${index + 1}", 0.0, start(index))

    fun end(index: Int) = Place("${index + 1}", 1.0, start(index + 1).coerceAtMost(1.0))

    fun index(progress: Double) = ((progress * count).roundToInt() - 1).coerceIn(0, count - 1)

    fun chapter(
        title: String,
        index: Int,
        level: Int,
    ) = Chapter(title, "${index + 1}", level, start(index))

    private fun start(index: Int) = (index + 1.0) / count
}

fun List<String>.comicPages(): List<String> =
    filter { it.substringAfterLast('.').lowercase() in PICTURES && !it.substringAfterLast('/').startsWith('.') }
        .map { name -> name to PARTS.findAll(name.lowercase()).map { it.value }.toList() }
        .sortedWith { (_, a), (_, b) -> a.compareParts(b) }
        .map { it.first }

private fun List<String>.compareParts(other: List<String>): Int {
    for ((a, b) in zip(other)) {
        val order =
            if (a.first().isDigit() && b.first().isDigit()) {
                val (x, y) = a.trimStart('0') to b.trimStart('0')
                compareValuesBy(x, y, String::length, { it })
            } else {
                a.compareTo(b)
            }
        if (order != 0) return order
    }
    return size.compareTo(other.size)
}
