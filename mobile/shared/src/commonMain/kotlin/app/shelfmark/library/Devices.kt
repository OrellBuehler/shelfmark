package app.shelfmark.library

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import kotlin.math.roundToLong

private const val EMAIL = "email"

@Serializable
internal data class Fleet(
    val email: Mailbox? = null,
    val devices: List<EReader> = emptyList(),
    val queue: List<Parcel> = emptyList(),
) {
    val readers get() = devices + listOfNotNull(email?.let { EReader(EMAIL, it.address, EMAIL, auto = it.auto, rules = it.rules) })
}

@Serializable
internal data class Mailbox(
    val address: String,
    val auto: Boolean = false,
    val rules: Rules? = null,
)

@Serializable
data class Rules(
    val match: List<Rule> = emptyList(),
    val keep: Long? = null,
) {
    val text: String
        get() {
            val all = match.map { it.text }
            val which = if (all.size > 2) "${all.take(2).joinToString()} or ${all.size - 2} more" else all.joinToString(" or ")
            return when {
                keep != null -> "Keeps ${count(keep, "unread book")} on it" + if (which.isEmpty()) "" else ", $which"
                which.isEmpty() -> EVERY
                else -> "New books $which"
            }
        }

    companion object {
        const val EVERY = "Every new book"
    }
}

@Serializable
data class Rule(
    val field: String,
    val value: String,
) {
    val text
        get() =
            when (field) {
                "author" -> "by $value"
                "tag" -> "tagged $value"
                else -> "in $value"
            }
}

@Serializable
data class Condition(
    val battery: Long? = null,
    val charging: Boolean? = null,
    val model: String? = null,
    val free: Long? = null,
    val total: Long? = null,
)

@Serializable
data class Visit(
    val ok: Boolean,
    val received: Long = 0,
    val removed: Long = 0,
    val failed: Long = 0,
    val error: String? = null,
) {
    val text
        get() =
            if (ok) {
                listOf(received to "new", removed to "removed", failed to "failed")
                    .filter { it.first > 0 }
                    .joinToString { (number, what) -> "${grouped(number)} $what" }
                    .ifEmpty { "Nothing new" }
            } else {
                error ?: "Did not work"
            }
}

@Serializable
data class EReader(
    val target: String,
    val name: String,
    private val kind: String,
    val lastSeen: Long? = null,
    internal val state: Condition? = null,
    val auto: Boolean = false,
    internal val rules: Rules? = null,
    val removeFinished: Boolean = false,
    val files: Int? = null,
    internal val lastSync: Visit? = null,
) {
    val isEmail get() = kind == EMAIL
    val removesFinished get() = kind == "koreader"
    val sends get() = rules?.text ?: Rules.EVERY
    val facts get() =
        listOfNotNull(
            state?.model?.let { Fact("Model", it) },
            state?.battery?.let { Fact("Battery", "$it%" + if (state.charging == true) ", charging" else "") },
            state?.free?.let { Fact("Storage", "${size(it)} free" + (state.total?.let { total -> " of ${size(total)}" } ?: "")) },
            lastSync?.let { Fact("Last sync", it.text) },
        )
}

enum class Delivery(
    val label: String,
) {
    Absent("Send"),
    Waiting("Don't send"),
    Failed("Send again"),
    There("Remove"),
    Leaving("Keep"),
    Gone("Send again"),
}

@Serializable
data class Parcel(
    val target: String,
    val bookId: Long,
    val title: String,
    private val queued: String? = null,
    private val delivered: String? = null,
    private val error: String? = null,
    private val onDevice: Boolean = false,
    private val removing: Boolean = false,
    private val authors: List<String> = emptyList(),
) {
    val byline get() = authors.joinToString()
    internal val words get() = "$title $byline".folded()
    val state
        get() =
            when {
                error != null -> Delivery.Failed
                removing -> Delivery.Leaving
                onDevice -> Delivery.There
                delivered != null -> Delivery.Gone
                queued != null -> Delivery.Waiting
                else -> Delivery.Absent
            }
    val text
        get() =
            when (state) {
                Delivery.Absent -> "Not sent"
                Delivery.Waiting -> if (target == EMAIL) "On its way" else "Waiting for the next sync"
                Delivery.Failed -> error.orEmpty()
                Delivery.There -> "On the device"
                Delivery.Leaving -> "Will be removed at the next sync"
                Delivery.Gone -> "Sent"
            }
}

data class DeviceFile(
    val path: String,
    val size: Long,
    private val title: String? = null,
    private val authors: String? = null,
    private val bookId: Long? = null,
    private val bookTitle: String? = null,
    private val source: String? = null,
    private val unlinked: Boolean = false,
    val removing: Boolean = false,
) {
    val name get() = title?.ifBlank { null } ?: path.substringAfterLast('/')
    val isKnown get() = bookId != null && !unlinked
    val facts get() =
        listOfNotNull(
            authors
                ?.lines()
                ?.filter {
                    it.isNotBlank()
                }?.joinToString()
                ?.ifEmpty { null },
            size(size),
            path,
        ).joinToString(" · ")
    val state
        get() =
            when {
                removing -> "Will be removed at the next sync"
                !isKnown -> "Not in your library"
                source == "sent" -> "Sent by Shelfmark"
                bookTitle != null && bookTitle != name -> "In your library as $bookTitle"
                else -> "In your library"
            }
    internal val words get() = listOfNotNull(title, authors, path, bookTitle).joinToString(" ").folded()
}

data class Folder(
    val target: String,
    val isCut: Boolean = false,
    val problem: Problem? = null,
    internal val all: List<DeviceFile>? = null,
) {
    fun find(
        search: String,
        unknown: Boolean,
    ): List<DeviceFile>? {
        val words = search.words()
        return all?.filter { file -> !(unknown && file.isKnown) && file.words.let { text -> words.all { it in text } } }
    }
}

fun size(bytes: Long): String {
    val (unit, name) = listOf(1_000_000_000L to "GB", 1_000_000L to "MB", 1_000L to "KB").find { bytes >= it.first } ?: (1L to "B")
    val tenths = (bytes * 10.0 / unit).roundToLong()
    return if (tenths >= 1000 || tenths % 10 == 0L) "${(tenths / 10.0).roundToLong()} $name" else "${tenths / 10}.${tenths % 10} $name"
}

class Devices internal constructor(
    private val reach: suspend (suspend (Server) -> Unit) -> Problem?,
    private val keep: (String) -> Unit,
) {
    private val known = MutableStateFlow<List<EReader>?>(null)
    private val queue = MutableStateFlow(emptyList<Parcel>())
    private val opened = MutableStateFlow<Folder?>(null)

    val readers: StateFlow<List<EReader>?> = known.asStateFlow()
    val parcels: StateFlow<List<Parcel>> = queue.asStateFlow()
    val folder: StateFlow<Folder?> = opened.asStateFlow()

    internal fun load(saved: String?) = show(saved?.let { runCatching { json.decodeFromString<Fleet>(it) }.getOrNull() })

    internal fun clear() {
        show(null)
        opened.value = null
    }

    suspend fun refresh(): Problem? = reach(::fetch)

    fun parcels(
        book: Entry,
        readers: List<EReader>,
        sent: List<Parcel>,
    ): List<Parcel> =
        readers.map { reader ->
            sent.find { it.target == reader.target && it.bookId == book.id } ?: Parcel(reader.target, book.id, book.title)
        }

    fun sent(
        target: String,
        search: String,
        all: List<Parcel>,
    ): List<Parcel> {
        val words = search.words()
        return all.filter { parcel -> parcel.target == target && parcel.words.let { text -> words.all { it in text } } }
    }

    suspend fun move(parcel: Parcel): Problem? =
        change { server ->
            when (parcel.state) {
                Delivery.Waiting -> server.unsend(parcel)
                Delivery.There -> server.takeOff(parcel)
                else -> server.send(parcel)
            }
        }

    suspend fun forget(parcel: Parcel): Problem? = change { it.unsend(parcel) }

    suspend fun setAuto(
        reader: EReader,
        on: Boolean,
    ): Problem? {
        show(reader.copy(auto = on))
        return change { it.setAuto(reader.target, on) }.also { if (it != null) show(reader) }
    }

    suspend fun setRemoveFinished(
        reader: EReader,
        on: Boolean,
    ): Problem? {
        show(reader.copy(removeFinished = on))
        return change { it.setRemoveFinished(reader.target, on) }.also { if (it != null) show(reader) }
    }

    suspend fun open(target: String): Problem? {
        opened.update { it?.takeIf { it.target == target } ?: Folder(target) }
        return list(target)
    }

    fun removal(files: List<DeviceFile>): Fact {
        val one = files.singleOrNull()
        val hint = if (one != null) "It is deleted" else "They are deleted"
        val unknown = files.count { !it.isKnown }
        val copies =
            when {
                unknown == 0 -> ""
                one != null -> " It is not in your library, so this may be the only copy."
                unknown == 1 -> " 1 of them is not in your library, so this may be the only copy."
                else -> " ${grouped(unknown.toLong())} of them are not in your library, so these may be the only copies."
            }
        return Fact("Remove ${one?.name ?: count(files.size.toLong(), "file")}?", "$hint from the device at its next sync.$copies")
    }

    suspend fun setRemoving(
        target: String,
        files: List<DeviceFile>,
        on: Boolean,
    ): Problem? = reach { it.removeFiles(target, files.map { file -> file.path }, on) } ?: list(target).also { refresh() }

    private suspend fun list(target: String): Problem? {
        var found: Folder? = null
        val problem = reach { found = it.files(target) }
        opened.update { before -> if (before?.target == target) found ?: before.copy(problem = problem) else before }
        return problem
    }

    private suspend fun change(work: suspend (Server) -> Unit): Problem? = reach(work) ?: refresh().let { null }

    private suspend fun fetch(server: Server) {
        val found = server.fleet()
        show(found)
        keep(json.encodeToString(found))
    }

    private fun show(reader: EReader) = known.update { all -> all?.map { if (it.target == reader.target) reader else it } }

    private fun show(found: Fleet?) {
        known.value = found?.readers
        queue.value = found?.queue.orEmpty()
    }
}
