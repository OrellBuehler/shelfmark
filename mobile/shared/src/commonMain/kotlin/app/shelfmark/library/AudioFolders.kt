package app.shelfmark.library

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.decodeFromJsonElement
import kotlin.time.Instant

@Serializable
data class AudioFolder(
    val id: Long,
    val path: String,
    val inLibrary: Boolean = false,
    val managed: Boolean = false,
    private val label: String? = null,
    val enabled: Boolean = true,
    private val lastScan: String? = null,
    private val lastScanOk: Boolean? = null,
    private val audiobooks: Long = 0,
    val missing: Long = 0,
    val available: Boolean = true,
) {
    val name get() = label ?: path.trimEnd('/', '\\').substringAfterLast('/').substringAfterLast('\\')
    val scanned get() = lastScan?.let(Instant::parseOrNull)?.toEpochMilliseconds()
    val scanFailed get() = lastScanOk == false
    val facts get() =
        listOfNotNull(count(audiobooks, "audiobook"), "${grouped(missing)} missing".takeIf { missing > 0 }).joinToString(" · ")
    val removal get() = Fact("Remove $name?", "Its audiobooks disappear from the library. Your files are not deleted.")
    val forgetting get() =
        Fact("Forget ${count(missing, "missing audiobook")}?", "They are removed from Shelfmark's list. Your files are never touched.")
}

@Serializable
internal data class AudioStatus(
    val roots: List<AudioFolder> = emptyList(),
    val issues: List<Issue> = emptyList(),
) {
    @Serializable
    data class Issue(
        val rootId: Long,
        val path: String,
        val set: String? = null,
    )
}

@Serializable
data class Directory(
    val path: String,
    val parent: String? = null,
    val dirs: List<Place> = emptyList(),
) {
    @Serializable
    data class Place(
        val name: String,
        val path: String,
    )
}

@Serializable
private data class Scanned(
    val audiobooks: Long = 0,
    val added: Long = 0,
    val updated: Long = 0,
    val missing: Long = 0,
    val complete: Boolean = true,
) {
    val text: String
        get() {
            val all = count(audiobooks, "audiobook")
            if (!complete) return "A folder could not be reached. $all found, and nothing was marked as missing."
            val news = listOf(added to "new", updated to "updated", missing to "missing").filter { it.first > 0 }
            return (listOf(all) + news.map { (number, what) -> "${grouped(number)} $what" }).joinToString()
        }
}

class AudioFolders internal constructor(
    private val scope: CoroutineScope,
    private val reach: suspend (suspend (Server) -> Unit) -> Refused?,
    private val refresh: suspend () -> Unit,
) {
    private val known = MutableStateFlow<List<AudioFolder>?>(null)
    private val found = MutableStateFlow(0)
    private val opened = MutableStateFlow<Directory?>(null)

    val all: StateFlow<List<AudioFolder>?> = known.asStateFlow()
    val issues: StateFlow<Int> = found.asStateFlow()
    val directory: StateFlow<Directory?> = opened.asStateFlow()

    val scanning = Errand("audio_scan", reach, ::looking, { json.decodeFromJsonElement<Scanned>(it).text }, ::renew)

    internal fun clear() {
        scope.coroutineContext.cancelChildren()
        scanning.clear()
        known.value = null
        found.value = 0
        opened.value = null
    }

    suspend fun load(): String? =
        tell { server ->
            val status = server.audioStatus()
            known.value = status.roots
            found.value = status.issues.distinctBy { it.set ?: "${it.rootId}|${it.path}" }.size
        }

    suspend fun browse(path: String?): String? = tell { opened.value = it.directory(path) }

    suspend fun add(path: String?): String? {
        var added: AudioFolder? = null
        return change { added = it.addAudioFolder(path) }.also { added?.let(::scan) }
    }

    suspend fun setEnabled(
        folder: AudioFolder,
        on: Boolean,
    ): String? = change { it.setAudioFolder(folder.id, "enabled", on) }

    suspend fun setManaged(
        folder: AudioFolder,
        on: Boolean,
    ): String? = change { it.setAudioFolder(folder.id, "managed", on) }

    suspend fun locate(
        folder: AudioFolder,
        path: String,
    ): String? = change { it.locateAudioFolder(folder.id, path) }

    suspend fun remove(folder: AudioFolder): String? = change { it.removeAudioFolder(folder.id) }

    suspend fun forgetMissing(folder: AudioFolder): String? = change { it.forgetMissing(folder.id) }

    fun scan(folder: AudioFolder?) {
        val args = folder?.let { mapOf<String, JsonElement>("rootIds" to JsonArray(listOf(JsonPrimitive(it.id)))) }.orEmpty()
        scope.launch { scanning.run(args) }
    }

    private suspend fun renew() {
        load()
        refresh()
    }

    private suspend fun change(work: suspend (Server) -> Unit): String? {
        val problem = tell(work)
        if (problem == null) renew() else load()
        return problem
    }

    private suspend fun tell(work: suspend (Server) -> Unit): String? = reach(work)?.text
}

private fun looking(step: Step) =
    when (step.phase) {
        "walking" -> Stage("Looking for audiobooks", if (step.total > 0) step.counted else "${count(step.done, "file")} so far", step.part)
        "reading" -> Stage("Reading tags", step.counted, step.part)
        else -> Stage("Finishing up")
    }
