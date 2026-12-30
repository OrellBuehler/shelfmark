package app.shelfmark.library

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

private const val PAUSE = 300L
private const val AGAIN = 2_000L

class Passage(
    val quote: Quote,
    val before: String,
    val text: String,
    val after: String,
    val page: Int?,
)

class Volume(
    val entry: Entry,
    val passages: List<Passage>,
    internal val format: String,
)

class Passages(
    val search: String,
    val volumes: List<Volume> = emptyList(),
    val closest: Boolean = false,
    val more: Boolean = false,
    val left: Int = 0,
    val unread: Int = 0,
    val problem: Problem? = null,
)

class Inside internal constructor(
    private val reach: suspend (suspend (Server) -> Unit) -> Problem?,
) {
    private val last = MutableStateFlow<Passages?>(null)

    val found: StateFlow<Passages?> = last.asStateFlow()

    internal fun clear() {
        last.value = null
    }

    suspend fun search(text: String) {
        val search = text.trim()
        if (search.isEmpty()) return clear()
        val before = last.value
        if (before?.search == search && before.problem == null && before.left == 0) return
        if (before != null && before.search != search) delay(PAUSE)
        while (true) {
            var found: Passages? = null
            val problem = reach { found = it.inside(search) }
            last.value = found ?: Passages(search, problem = problem)
            if (found == null || found.left == 0) return
            delay(AGAIN)
        }
    }
}
