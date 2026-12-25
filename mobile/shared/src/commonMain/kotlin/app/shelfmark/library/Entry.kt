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
    val languages: List<String> = emptyList(),
    val hasCover: Boolean = false,
    val size: Long = 0,
    val timestamp: String = "",
    val pubdate: String? = null,
    val lastModified: String = "",
    val myRating: Int? = null,
    val audiobookId: Long? = null,
    val audio: Audio? = null,
    internal val status: String? = null,
    @Transient val file: String? = null,
    @Transient val audioSaved: Boolean = false,
) {
    val byline get() = authors.joinToString(" & ")
    val place get() = series?.let { "$it #${seriesIndex.toString().removeSuffix(".0")}" }
    val year get() = pubdate?.take(4)
    val format get() = file?.substringAfterLast('.')?.uppercase() ?: READABLE.find { it in formats }
    val readable get() = format != null
    val playable get() = audiobookId != null && (audioSaved || audio?.state == PRESENT)
    val isAudiobook get() = id < 0
    val audioKey get() = -(audiobookId ?: 0)
    val pictured get() = hasCover || playable && audio?.hasCover == true
    internal val cover get() = if (isAudiobook || !hasCover) "a/$audiobookId" else "$id"
    val authorSorts get() = authorSort.split(" & ").takeIf { it.size == authors.size } ?: authors
    val state get() = Status.entries.find { it.sent == status }
    val paint get() = paint(id)
}

private val paints = listOf(0xFF0D4F4A, 0xFF6B2D3E, 0xFF1D2B53, 0xFF7A4A1E, 0xFF2F5D35, 0xFF4A3A6B, 0xFF24505F)

internal fun paint(seed: Long) = paints[seed.mod(paints.size)]

enum class Status(
    val label: String,
) {
    Want("Want to read"),
    Reading("Reading"),
    Read("Read"),
    ;

    internal val sent = name.lowercase()
}

internal const val EPUB = "EPUB"
internal const val PDF = "PDF"
private val READABLE = listOf(EPUB, PDF, "CBZ")
