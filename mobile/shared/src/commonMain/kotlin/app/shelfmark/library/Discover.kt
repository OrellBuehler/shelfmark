package app.shelfmark.library

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient

enum class Wish(
    internal val sent: String,
) {
    Wanted("want"),
    Hidden("hidden"),
}

@Serializable
data class Shop(
    val label: String,
    val url: String,
)

@Serializable
data class Country(
    val code: String,
    val name: String,
)

@Serializable
data class Tip(
    val key: String,
    val title: String,
    private val kind: String = "ebook",
    val authors: List<String> = emptyList(),
    val narrators: List<String> = emptyList(),
    val series: String? = null,
    val seriesIndex: Double? = null,
    val year: Int? = null,
    internal val description: String? = null,
    val coverUrl: String? = null,
    val rating: Double? = null,
    private val ratingCount: Long? = null,
    val subjects: List<String> = emptyList(),
    private val language: String? = null,
    private val isbn: String? = null,
    private val asin: String? = null,
    private val url: String? = null,
    val links: List<Shop> = emptyList(),
    internal val gutenbergId: Long? = null,
    val owned: Long? = null,
    internal val mark: String? = null,
) {
    val byline get() = authors.joinToString()
    val isAudiobook get() = kind == "audiobook"
    val isFree get() = gutenbergId != null && owned == null
    val wish get() = Wish.entries.find { it.sent == mark }
    val place get() = series?.let { name -> seriesIndex?.let { "$name #${it.toString().removeSuffix(".0")}" } ?: name }
    val paint get() = paint(title.hashCode().toLong())
    val hasMoreText get() = description == null && key.startsWith("ol:")
    val text get() = description?.withoutTags().orEmpty()
}

@Serializable
data class Idea(
    val id: String,
    val title: String,
    private val group: String,
    val reason: String? = null,
    @Transient internal val found: List<Tip>? = null,
    @Transient val problem: Problem? = null,
) {
    val isPersonal get() = group == "forYou"
    val tips get() = found?.filter { it.wish != Wish.Hidden }
}

data class Hits(
    val search: String,
    val tips: List<Tip>? = null,
    val problem: Problem? = null,
)

class Discover internal constructor(
    private val reach: suspend (suspend (Server) -> Unit) -> Problem?,
    private val keep: (String, String) -> Unit,
    private val onAdded: suspend () -> Unit,
) {
    private val shelves = MutableStateFlow<List<Idea>?>(null)
    private val marked = MutableStateFlow(emptyList<Tip>())
    private val hits = MutableStateFlow<Hits?>(null)
    private val places = MutableStateFlow(emptyList<Country>())
    private val place = MutableStateFlow("us")
    private val texts = MutableStateFlow(emptyMap<String, String>())
    private val loading = MutableStateFlow(emptySet<String>())
    private var last: Tip? = null

    val ideas: StateFlow<List<Idea>?> = shelves.asStateFlow()
    val wishes: StateFlow<List<Tip>> = marked.asStateFlow()
    val found: StateFlow<Hits?> = hits.asStateFlow()
    val countries: StateFlow<List<Country>> = places.asStateFlow()
    val country: StateFlow<String> = place.asStateFlow()

    internal fun load(
        country: String,
        wishes: String?,
    ) {
        place.value = country
        marked.value = wishes?.let { runCatching { json.decodeFromString<List<Tip>>(it) }.getOrNull() }.orEmpty()
    }

    internal fun clear() {
        shelves.value = null
        marked.value = emptyList()
        hits.value = null
        last = null
        texts.value = emptyMap()
    }

    suspend fun refresh(): Problem? =
        reach { server ->
            val country = place.value
            val found = server.ideas(country)
            keep(server.wishes(country))
            if (places.value.isEmpty()) places.value = server.countries()
            loading.value = emptySet()
            shelves.value = found
        }

    suspend fun choose(country: String): Problem? {
        place.value = country
        keep(COUNTRY, country)
        shelves.value = null
        hits.value?.let { search(it.search) }
        return refresh()
    }

    suspend fun load(idea: Idea) {
        if (idea.found != null || idea.id in loading.getAndUpdate { it + idea.id }) return
        val before = place.value
        var tips: List<Tip>? = null
        val problem =
            try {
                reach { tips = it.tips(idea.id, before) }
            } finally {
                loading.update { it - idea.id }
            }
        if (place.value != before) return
        shelves.update { all -> all?.map { if (it.id == idea.id) it.copy(found = tips, problem = problem) else it } }
    }

    suspend fun search(text: String) {
        val search = text.trim()
        if (search.length < 2) {
            hits.value = null
            return
        }
        hits.value = Hits(search)
        var tips: List<Tip>? = null
        val problem = reach { tips = it.search(search, place.value) }
        hits.update { if (it?.search == search) Hits(search, tips, problem) else it }
    }

    suspend fun mark(
        tip: Tip,
        wish: Wish?,
    ): Problem? {
        val next = tip.copy(mark = wish?.sent)
        show(next)
        return reach { server ->
            server.setWish(next, wish)
            keep(server.wishes(place.value))
        }.also { if (it != null) show(tip) }
    }

    suspend fun text(tip: Tip): String {
        if (!tip.hasMoreText) return tip.text
        texts.value[tip.key]?.let { return it }
        reach { server ->
            val text = server.text(tip.key).withoutTags()
            texts.update { it + (tip.key to text) }
        }
        return texts.value[tip.key].orEmpty()
    }

    suspend fun add(tip: Tip): Problem? {
        val wanted = tip.gutenbergId ?: return null
        return reach { show(tip.copy(owned = it.add(wanted))) }.also { if (it == null) onAdded() }
    }

    fun tip(key: String): Tip? =
        (hits.value?.tips.orEmpty() + shelves.value.orEmpty().flatMap { it.found.orEmpty() } + marked.value + listOfNotNull(last))
            .find { it.key == key }

    private fun keep(answer: String) {
        val found = json.decodeFromString<List<Tip>>(answer)
        keep(WISHES, answer)
        marked.value = found
    }

    private fun show(tip: Tip) {
        fun List<Tip>.with() = map { if (it.key == tip.key) tip else it }
        last = tip
        shelves.update { all -> all?.map { it.copy(found = it.found?.with()) } }
        hits.update { it?.copy(tips = it.tips?.with()) }
        marked.update { all -> (if (all.any { it.key == tip.key }) all.with() else listOf(tip) + all).filter { it.mark != null } }
    }

    internal companion object {
        const val COUNTRY = "country"
        const val WISHES = "wishes"
    }
}
