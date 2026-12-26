package app.shelfmark.reader

import kotlinx.io.buffered
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.io.readString
import kotlinx.serialization.json.Json

data class Book(
    val id: Long,
    val title: String,
    val path: String,
)

class Shelf(
    folder: String,
) {
    private val json = Json { ignoreUnknownKeys = true }
    private val file = Path(folder, "look.json")
    private val guide = Path(folder, "guided")
    val needsGuide get() = !SystemFileSystem.exists(guide)

    init {
        SystemFileSystem.createDirectories(Path(folder))
    }

    fun guided() = SystemFileSystem.sink(guide).close()

    fun look(): Look {
        if (!SystemFileSystem.exists(file)) return Look()
        val text = SystemFileSystem.source(file).buffered().use { it.readString() }
        return runCatching { json.decodeFromString<Look>(text) }.getOrNull() ?: Look()
    }
}
