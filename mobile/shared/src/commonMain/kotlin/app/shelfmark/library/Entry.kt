package app.shelfmark.library

import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient

@Serializable
data class Entry(
    val id: Long,
    val title: String,
    val sort: String = title,
    val authors: List<String> = emptyList(),
    val authorSort: String = "",
    val series: String? = null,
    val seriesIndex: Double = 1.0,
    val tags: List<String> = emptyList(),
    val publisher: String? = null,
    val rating: Int? = null,
    val formats: List<String> = emptyList(),
    val hasCover: Boolean = false,
    val size: Long = 0,
    val timestamp: String = "",
    val pubdate: String? = null,
    val lastModified: String = "",
    @Transient val file: String? = null,
) {
    val byline get() = authors.joinToString(" & ")
    val place get() = series?.let { "$it ${seriesIndex.toString().removeSuffix(".0")}" }
    val year get() = pubdate?.take(4)
    val readable get() = EPUB in formats
}

internal const val EPUB = "EPUB"
