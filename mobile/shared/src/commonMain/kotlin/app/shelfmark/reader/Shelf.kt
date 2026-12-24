package app.shelfmark.reader

import kotlinx.io.buffered
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.io.readString
import kotlinx.io.writeString
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

data class Book(
    val title: String,
    val path: String,
)

class Shelf(
    private val folder: String,
) {
    private val json = Json { ignoreUnknownKeys = true }

    init {
        SystemFileSystem.createDirectories(Path(folder))
    }

    fun books(): List<Book> =
        SystemFileSystem
            .list(Path(folder))
            .filter { it.name.endsWith(EPUB, ignoreCase = true) }
            .map { Book(it.name.dropLast(EPUB.length), it.toString()) }
            .sortedBy { it.title.lowercase() }

    fun pathFor(fileName: String): String {
        val name = fileName.substringAfterLast('/')
        return Path(folder, if (name.endsWith(EPUB, ignoreCase = true)) name else name + EPUB).toString()
    }

    fun place(book: Book): Place? = read(book.path + PLACE)

    fun savePlace(
        book: Book,
        place: Place,
    ) = write(book.path + PLACE, json.encodeToString(place))

    fun look(): Look = read(Path(folder, LOOK).toString()) ?: Look()

    fun saveLook(look: Look) = write(Path(folder, LOOK).toString(), json.encodeToString(look))

    private inline fun <reified T> read(path: String): T? {
        val file = Path(path)
        if (!SystemFileSystem.exists(file)) return null
        val text = SystemFileSystem.source(file).buffered().use { it.readString() }
        return runCatching { json.decodeFromString<T>(text) }.getOrNull()
    }

    @OptIn(ExperimentalUuidApi::class)
    private fun write(
        path: String,
        text: String,
    ) {
        val next = Path("$path.${Uuid.random()}.new")
        SystemFileSystem.sink(next).buffered().use { it.writeString(text) }
        SystemFileSystem.atomicMove(next, Path(path))
    }

    private companion object {
        const val EPUB = ".epub"
        const val PLACE = ".place.json"
        const val LOOK = "look.json"
    }
}
