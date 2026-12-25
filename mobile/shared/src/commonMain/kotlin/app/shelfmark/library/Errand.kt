package app.shelfmark.library

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonElement

private const val PAUSE = 500L
private const val LONGEST = 8_000L

internal data class Step(
    val isEnd: Boolean = true,
    val phase: String = "",
    val done: Long = 0,
    val total: Long = 0,
    val current: String? = null,
    val item: Long = 1,
    val items: Long = 1,
    val result: JsonElement? = null,
    val message: String? = null,
) {
    val part get() = if (total > 0) (done.toFloat() / total).coerceAtMost(1f) else null
    val counted get() = "${grouped(done)} of ${grouped(total)}"

    companion object {
        fun failed(message: String) = Step(message = message)
    }
}

data class Stage(
    val title: String,
    val detail: String = "",
    val part: Float? = null,
    val isStopping: Boolean = false,
)

class Errand internal constructor(
    private val reach: suspend (suspend (Server) -> Unit) -> Refused?,
    private val describe: (Step) -> Stage,
    private val report: (JsonElement) -> String,
    private val after: suspend () -> Unit,
) {
    private val going = MutableStateFlow<Stage?>(null)
    private val last = MutableStateFlow<String?>(null)

    val stage: StateFlow<Stage?> = going.asStateFlow()
    val outcome: StateFlow<String?> = last.asStateFlow()

    internal suspend fun run(start: suspend (Server) -> Long) {
        if (!going.compareAndSet(null, Stage("Starting"))) return
        last.value = null
        val end = follow(start)
        val text =
            try {
                end.result?.let(report) ?: end.message ?: "Cancelled"
            } catch (_: SerializationException) {
                Refused(Problem.Outdated).text
            }
        after()
        last.value = text
        going.value = null
    }

    fun stop() = going.update { it?.copy(isStopping = true) }

    internal fun clear() {
        last.value = null
        going.value = null
    }

    private suspend fun follow(start: suspend (Server) -> Long): Step {
        var started: Long? = null
        reach { started = start(it) }?.let { return Step.failed(it.text) }
        val id = started ?: return Step.failed("The server reported an error.")
        var pause = PAUSE
        var asked = false
        while (true) {
            delay(pause)
            if (!asked && going.value?.isStopping == true) asked = reach { it.stop(id) } == null
            var step: Step? = null
            val refused = reach { step = it.step(id) }
            if (refused?.problem == Problem.SignedOut || refused?.problem == Problem.Outdated) return Step.failed(refused.text)
            pause = if (refused == null) PAUSE else minOf(pause * 2, LONGEST)
            val found = step ?: continue
            if (found.isEnd) return found
            going.update { describe(found).copy(isStopping = it?.isStopping == true) }
        }
    }
}
