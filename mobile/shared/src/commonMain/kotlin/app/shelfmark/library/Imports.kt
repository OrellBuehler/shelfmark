package app.shelfmark.library

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import kotlinx.serialization.Serializable

@Serializable
internal data class Outcome(
    val bookId: Long? = null,
    val error: String? = null,
)

class Upload(
    val name: String,
    private val path: String,
) {
    internal suspend fun <T> use(work: suspend (Path) -> T): T =
        try {
            work(Path(path))
        } finally {
            remove()
        }

    internal fun remove() = SystemFileSystem.delete(Path(path), mustExist = false)
}

data class Import(
    val name: String,
    val progress: Float = 0f,
    val book: Long? = null,
    val problem: String? = null,
) {
    val isDone get() = book != null || problem != null
}

fun summary(imports: List<Import>): String {
    val done = imports.count { it.isDone }
    val added = imports.count { it.book != null }
    return if (done == imports.size) "${count(added.toLong(), "book")} added" else "Adding book ${done + 1} of ${imports.size}"
}

class Imports internal constructor(
    private val scope: CoroutineScope,
    private val tell: suspend (suspend (Server) -> Unit) -> String?,
    private val refresh: suspend () -> Unit,
) {
    private val list = MutableStateFlow(emptyList<Import>())
    private var last: Job? = null

    val all: StateFlow<List<Import>> = list.asStateFlow()

    fun add(files: List<Upload>) {
        val first = list.value.size
        list.update { it + files.map { file -> Import(file.name) } }
        val before = last
        last =
            scope.launch {
                before?.join()
                files.forEachIndexed { n, file -> send(first + n, file) }
                refresh()
            }
    }

    private suspend fun send(
        index: Int,
        file: Upload,
    ) {
        var outcome = Outcome()
        val problem =
            tell { server ->
                val token = file.use { server.upload(it, file.name) { progress -> change(index) { copy(progress = progress) } } }
                outcome = server.addBook(token)
            }
        change(index) { copy(progress = 1f, book = outcome.bookId, problem = problem ?: outcome.error) }
    }

    fun clear() {
        if (list.value.all { it.isDone }) list.value = emptyList()
    }

    private fun change(
        index: Int,
        change: Import.() -> Import,
    ) = list.update { all -> all.mapIndexed { n, item -> if (n == index) item.change() else item } }
}
