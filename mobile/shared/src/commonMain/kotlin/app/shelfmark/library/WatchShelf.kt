package app.shelfmark.library

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable

enum class OnWatch(
    val text: String,
) {
    Waiting("Waiting for your watch"),
    Coming("Downloading to your watch"),
    There("On your watch"),
    Leaving("Your watch will remove it"),
    Failed("Your watch couldn't download it. Check its free space."),
}

data class Carried(
    internal val states: Map<Long, OnWatch>,
) {
    fun state(entry: Entry): OnWatch? = states[entry.audiobookId]
}

@Serializable
internal data class WatchOrder(
    val audiobook: Long,
    val stays: Boolean,
    val number: Long,
)

@Serializable
internal data class WatchNews(
    val owner: String,
    val done: Long = 0,
    val books: Map<Long, OnWatch> = emptyMap(),
    val at: Long = 0,
)

@Serializable
internal data class WatchDuty(
    val done: Long = 0,
    val failed: Set<Long> = emptySet(),
)

internal val Account.owner get() = "$address $user"

class WatchShelf internal constructor(
    scope: CoroutineScope,
    private val account: StateFlow<Account?>,
    saved: String?,
    private val now: () -> Long,
    private val keep: (String) -> Unit,
) {
    private val orders = MutableStateFlow(saved?.let(::read).orEmpty())
    private val news = MutableStateFlow<WatchNews?>(null)

    val letter: Flow<String> = orders.map { json.encodeToString(it) }
    val books: StateFlow<Carried> =
        combine(orders, news, account) { orders, news, account ->
            val told = news?.takeIf { it.owner == account?.owner }
            val there = told?.books.orEmpty()
            val open = orders.filter { it.number > (told?.done ?: 0) }
            val coming =
                open.mapNotNull { (audiobook, stays) ->
                    val state = there[audiobook]
                    when {
                        stays -> audiobook to (state?.takeIf { it == OnWatch.There || it == OnWatch.Coming } ?: OnWatch.Waiting)
                        state != null -> audiobook to OnWatch.Leaving
                        else -> null
                    }
                }
            Carried(there + coming)
        }.stateIn(scope, SharingStarted.Eagerly, Carried(emptyMap()))

    fun bring(entry: Entry) = order(entry, stays = true)

    fun remove(entry: Entry) = order(entry, stays = false)

    private fun order(
        entry: Entry,
        stays: Boolean,
    ) {
        val id = entry.audiobookId ?: return
        orders.update { all ->
            val last = maxOf(all.maxOfOrNull { it.number } ?: 0, news.value?.done ?: 0)
            all.filter { it.audiobook != id } + WatchOrder(id, stays, maxOf(now(), last + 1))
        }
        keep(json.encodeToString(orders.value))
    }

    fun hear(text: String) {
        val told = runCatching { json.decodeFromString<WatchNews>(text) }.getOrNull() ?: return
        if (told.owner != account.value?.owner || told.at < (news.value?.at ?: 0)) return
        news.value = told
        val before = orders.value
        orders.update { all -> all.filter { it.number > told.done } }
        if (orders.value != before) keep(json.encodeToString(orders.value))
    }

    internal fun clear() {
        orders.value = emptyList()
        news.value = null
    }

    internal companion object {
        fun read(letter: String) = runCatching { json.decodeFromString<List<WatchOrder>>(letter) }.getOrNull()
    }
}
