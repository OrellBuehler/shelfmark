package app.shelfmark.library

import app.shelfmark.library.db.LibraryQueries
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import app.shelfmark.library.db.Heard as Place
import app.shelfmark.library.db.Listening as Row

internal const val PRESENT = "present"
internal const val REMOTE = "remote"
private const val AUDIO = "audio"

fun clock(time: Long): String {
    val seconds = time / 1000
    val parts = listOf(seconds / 60 % 60, seconds % 60).map { it.toString().padStart(2, '0') }
    return if (seconds < 3600) parts.joinToString(":").removePrefix("0") else "${seconds / 3600}:" + parts.joinToString(":")
}

@Serializable
data class Audio(
    val narrators: List<String> = emptyList(),
    val durationMs: Long = 0,
    val size: Long = 0,
    val hasCover: Boolean = false,
    internal val state: String = PRESENT,
)

data class Heard(
    val position: Long,
    val fraction: Double,
    val at: Long,
)

data class AudioChapter(
    val index: Int,
    val title: String,
    val start: Long,
    val end: Long,
)

@Serializable
internal data class Audiobook(
    val id: Long,
    val durationMs: Long = 0,
    val state: String = PRESENT,
    val files: List<File> = emptyList(),
    val chapters: List<Chapter> = emptyList(),
    val description: String? = null,
) {
    @Serializable
    data class File(
        val relPath: String,
        val kind: String,
        val size: Long,
        val durationMs: Long? = null,
        val title: String? = null,
    )

    @Serializable
    data class Chapter(
        val title: String,
        val startMs: Long,
    )

    val sounds get() = files.filter { it.kind == AUDIO }

    private val starts: List<Long>
        get() = sounds.runningFold(0L) { start, file -> start + length(file) }

    val duration get() = maxOf(durationMs, starts.last())

    private fun length(file: File) = file.durationMs ?: if (sounds.size == 1) durationMs else 0

    fun name(n: Int): String {
        val file = sounds[n]
        return "${prefix(id)}$n-${file.size}.${file.relPath.substringAfterLast('.').lowercase()}"
    }

    fun path(n: Int) = "/api/audiobooks/$id/files/$n"

    fun tracks(source: (Int) -> String) = sounds.zip(starts).mapIndexed { n, (file, start) -> Track(source(n), start, length(file)) }

    fun sections(): List<AudioChapter> {
        val marks =
            when {
                chapters.isNotEmpty() -> chapters.map { it.title to it.startMs }
                sounds.size > 1 -> sounds.zip(starts).map { (file, start) -> (file.title ?: file.name()) to start }
                else -> emptyList()
            }.filter { (_, start) -> start < duration }
        return marks.mapIndexed { n, (title, start) -> AudioChapter(n, title, start, marks.getOrNull(n + 1)?.second ?: duration) }
    }

    private fun File.name() = relPath.substringAfterLast('/').substringBeforeLast('.')

    companion object {
        fun prefix(id: Long) = "audio-$id-"
    }
}

@Serializable
internal data class SentListening(
    val id: String,
    val audiobook: Long,
    val start: Long,
    val at: Long,
    val seconds: Long,
    val position: Long,
    val fraction: Double,
)

@Serializable
internal data class FoundListening(
    val audiobook: Long,
    val at: Long,
    val position: Long,
    val fraction: Double,
)

internal class Listenings(
    private val table: LibraryQueries,
) {
    private val places = MutableStateFlow(emptyMap<Long, Heard>())
    val heard: StateFlow<Map<Long, Heard>> = places.asStateFlow()

    fun load() {
        places.value = table.heard().executeAsList().associate { it.audiobook to Heard(it.position, it.fraction, it.at) }
    }

    fun save(listening: SentListening) {
        with(listening) {
            table.setListening(Row(id, audiobook, start, at, seconds, position, fraction))
            put(audiobook, Heard(position, fraction, at))
        }
    }

    private fun put(
        audiobook: Long,
        heard: Heard,
    ) {
        table.setHeard(Place(audiobook, heard.position, heard.fraction, heard.at))
        places.update { it + (audiobook to heard) }
    }

    fun waiting() =
        table.listenings().executeAsList().map {
            SentListening(it.id, it.audiobook, it.start, it.at, it.seconds, it.position, it.fraction)
        }

    fun keep(
        sent: List<SentListening>,
        news: List<FoundListening>?,
    ) {
        if (news == null) return
        sent.forEach { table.listeningSent(it.id, it.at) }
        for (found in news) {
            if (table.listeningTo(found.audiobook).executeAsOne() > 0) continue
            put(found.audiobook, Heard(found.position, found.fraction, found.at))
        }
    }

    fun clear() {
        table.removeAudiobooks()
        table.removeHeard()
        table.removeListenings()
        places.value = emptyMap()
    }
}
