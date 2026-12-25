package app.shelfmark.library

import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import kotlinx.io.files.Path
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.encodeToJsonElement
import kotlin.time.Instant

private const val ISBN = "isbn"
private const val SUGGESTED = 5
private val years = Regex("""(\d{4})(?:-(\d{1,2})(?:-(\d{1,2}))?)?""")
private val unknown = Regex("^(0000|0101)-.*")

@Serializable
internal data class Metadata(
    val title: String? = null,
    val authors: List<String> = emptyList(),
    val series: String? = null,
    val seriesIndex: Double? = null,
    val tags: List<String> = emptyList(),
    val publisher: String? = null,
    val pubdate: String? = null,
    val languages: List<String> = emptyList(),
    val identifiers: Map<String, String> = emptyMap(),
    val comments: String? = null,
    val hasCover: Boolean = false,
) {
    fun draft(cover: String? = null) =
        Draft(
            title = title.orEmpty(),
            authors = authors,
            series = series.orEmpty(),
            number = seriesIndex.takeIf { series != null }?.plain().orEmpty(),
            tags = tags,
            publisher = publisher.orEmpty(),
            published = pubdate?.take(10)?.takeIf { !unknown.matches(it) }.orEmpty(),
            languages = languages,
            identifiers = identifiers,
            about = comments.orEmpty().withoutTags(),
            cover = cover,
            hasCover = hasCover,
        )
}

@Serializable
class Match internal constructor(
    val source: String,
    internal val metadata: Metadata,
    val coverUrl: String? = null,
) {
    val title get() = metadata.title.orEmpty()
    val byline get() = metadata.authors.joinToString(" & ")
    val paint get() = paint(title.hashCode().toLong())
    val detail get() =
        listOfNotNull(
            metadata
                .draft()
                .published
                .take(4)
                .ifEmpty { null },
            metadata.publisher,
            source,
        ).joinToString(" · ")
}

enum class Topic(
    val label: String,
) {
    Cover("Cover"),
    Title("Title"),
    Authors("Authors"),
    Series("Series"),
    Publisher("Publisher"),
    Published("Published"),
    Languages("Languages"),
    Tags("Tags"),
    Identifiers("Identifiers"),
    About("Description"),
}

data class Difference(
    val topic: Topic,
    val before: String,
    val after: String,
) {
    internal val same get() = before.trim().equals(after.trim(), ignoreCase = true)
    val suggested get() = before.isEmpty() || topic == Topic.Tags || topic == Topic.Identifiers
}

data class Draft(
    val title: String,
    val authors: List<String>,
    val series: String,
    val number: String,
    val tags: List<String>,
    val publisher: String,
    val published: String,
    val languages: List<String>,
    val identifiers: Map<String, String>,
    val about: String,
    val cover: String?,
    val hasCover: Boolean,
) {
    val isbn get() = identifiers[ISBN].orEmpty()
    val problem get() =
        when {
            title.isBlank() -> "The book needs a title."
            series.isNotBlank() && number.isNotBlank() && index() == null -> "The number in the series can't be read."
            published.isNotBlank() && date() == null -> "Write the date as a year or as year-month-day, like 1998-04-30."
            else -> null
        }

    fun names(topic: Topic): List<String> =
        when (topic) {
            Topic.Authors -> authors
            Topic.Series -> listOf(series)
            Topic.Tags -> tags
            Topic.Languages -> languages.map(::language)
            else -> emptyList()
        }

    fun add(
        topic: Topic,
        name: String,
    ): Draft {
        val names = names(topic)
        val new = name.trim()
        return if (new.isEmpty() || names.any { it.equals(new, ignoreCase = true) }) this else with(topic, names + new)
    }

    fun remove(
        topic: Topic,
        name: String,
    ) = with(topic, names(topic) - name)

    private fun with(
        topic: Topic,
        names: List<String>,
    ) = when (topic) {
        Topic.Authors -> copy(authors = names)
        Topic.Series -> copy(series = names.last())
        Topic.Tags -> copy(tags = names)
        Topic.Languages -> copy(languages = names.map(::languageCode))
        else -> this
    }

    fun withIsbn(isbn: String) = copy(identifiers = identifiers + (ISBN to isbn))

    fun compare(match: Match): List<Difference> {
        val other = match.metadata.draft(match.coverUrl)
        val taken = take(match, Topic.entries.toSet())
        return Topic.entries
            .filter { other.text(it).isNotEmpty() }
            .map { Difference(it, text(it), taken.text(it)) }
            .filter { !it.same }
    }

    fun take(
        match: Match,
        chosen: List<Difference>,
    ) = take(match, chosen.mapTo(mutableSetOf()) { it.topic })

    private fun take(
        match: Match,
        topics: Set<Topic>,
    ): Draft {
        val other = match.metadata.draft(match.coverUrl)

        fun <T> pick(
            topic: Topic,
            value: Draft.() -> T,
        ) = (if (topic in topics && other.text(topic).isNotEmpty()) other else this).value()
        return Draft(
            title = pick(Topic.Title) { title },
            authors = pick(Topic.Authors) { authors },
            series = pick(Topic.Series) { series },
            number = pick(Topic.Series) { number },
            tags = tags + pick(Topic.Tags) { tags }.filter { tag -> tags.none { it.equals(tag, ignoreCase = true) } },
            publisher = pick(Topic.Publisher) { publisher },
            published = pick(Topic.Published) { published },
            languages = pick(Topic.Languages) { languages },
            identifiers = identifiers + pick(Topic.Identifiers) { identifiers },
            about = pick(Topic.About) { about },
            cover = pick(Topic.Cover) { cover },
            hasCover = hasCover,
        )
    }

    private fun text(topic: Topic) =
        when (topic) {
            Topic.Cover -> cover ?: if (hasCover) "cover" else ""
            Topic.Title -> title
            Topic.Authors -> authors.joinToString()
            Topic.Series -> listOf(series, number.ifEmpty { null }?.let { "#$it" }.orEmpty()).joinToString(" ").trim()
            Topic.Publisher -> publisher
            Topic.Published -> published
            Topic.Languages -> languages.joinToString { language(it) }
            Topic.Tags -> tags.joinToString()
            Topic.Identifiers -> known().entries.joinToString { (name, value) -> "$name: $value" }
            Topic.About -> about
        }

    internal fun changes(before: Draft): JsonObject =
        JsonObject(
            buildMap {
                fun put(
                    name: String,
                    value: Draft.() -> JsonElement,
                ) {
                    if (value() != before.value()) put(name, value())
                }
                put("title") { JsonPrimitive(title.trim()) }
                put("authors") { names(authors) }
                put("series") { JsonPrimitive(series.trim()) }
                if (series.isNotBlank()) put("seriesIndex") { JsonPrimitive(index() ?: 1.0) }
                put("tags") { names(tags) }
                put("publisher") { JsonPrimitive(publisher.trim()) }
                put("pubdate") { JsonPrimitive(date()?.let { "${it}T00:00:00+00:00" }.orEmpty()) }
                put("languages") { names(languages) }
                put("identifiers") { json.encodeToJsonElement(known()) }
                put("comments") { JsonPrimitive(about.trim().paragraphs()) }
            },
        )

    private fun names(all: List<String>) = JsonArray(all.map(::JsonPrimitive))

    private fun known() = identifiers.mapValues { it.value.trim() }.filterValues { it.isNotEmpty() }

    private fun index() = number.trim().replace(',', '.').toDoubleOrNull()

    private fun date(): String? {
        val (year, month, day) = years.matchEntire(published.trim())?.destructured ?: return null
        val date = "$year-${month.ifEmpty { "1" }.padStart(2, '0')}-${day.ifEmpty { "1" }.padStart(2, '0')}"
        return date.takeIf { Instant.parseOrNull("${it}T00:00:00Z") != null }
    }
}

private fun Double.plain() = toString().removeSuffix(".0")

private fun String.paragraphs() =
    split(Regex("""\n\s*\n"""))
        .filter { it.isNotBlank() }
        .joinToString("") { part ->
            val text =
                part
                    .trim()
                    .replace("&", "&amp;")
                    .replace("<", "&lt;")
                    .replace(">", "&gt;")
            "<p>${text.replace("\n", "<br>")}</p>"
        }

class Editing internal constructor(
    val entry: Entry,
    private val tell: suspend (suspend (Server) -> Unit) -> String?,
    private val refresh: suspend () -> Unit,
    private val names: (Kind, String) -> List<String>,
) {
    private val found = MutableStateFlow<List<Match>?>(null)
    val matches: StateFlow<List<Match>?> = found.asStateFlow()

    var saved: Draft? = null
        private set

    suspend fun open(): String? = tell { saved = it.book(entry.id).draft() }

    suspend fun find(
        title: String,
        authors: String,
        isbn: String,
    ): String? {
        found.value = null
        val names = authors.split(',', '&', ';').map { it.trim() }.filter { it.isNotEmpty() }
        return tell { found.value = it.identify(title.trim(), names, isbn.trim()) }
    }

    fun suggest(
        topic: Topic,
        typed: String,
        draft: Draft,
    ): List<String> {
        if (typed.isBlank()) return emptyList()
        val found =
            when (topic) {
                Topic.Authors -> names(Kind.Authors, typed)
                Topic.Series -> names(Kind.Series, typed)
                Topic.Tags -> names(Kind.Tags, typed)
                Topic.Languages -> languages(typed)
                else -> emptyList()
            }
        return (found - draft.names(topic).toSet()).take(SUGGESTED)
    }

    suspend fun save(draft: Draft): String? {
        val before = saved ?: return null
        draft.problem?.let { return it }
        val patch = draft.changes(before)
        val cover = draft.cover
        if (patch.isEmpty() && cover == null) return null
        return change { server ->
            when {
                cover == null -> {}
                cover.isEmpty() -> server.removeCover(entry.id)
                "://" in cover -> server.fetchCover(entry.id, cover)
                else -> server.setCover(entry.id, server.upload(Path(cover), "cover.jpg"))
            }
            if (patch.isNotEmpty()) server.update(entry.id, patch)
        }
    }

    suspend fun add(file: Upload): String? =
        change { server ->
            file.use { server.addFormat(entry.id, server.upload(it, file.name)) }
        }

    suspend fun remove(format: String): String? = change { it.removeFormat(entry.id, format) }

    private suspend fun change(work: suspend (Server) -> Unit): String? =
        withContext(NonCancellable) { tell(work).also { if (it == null) refresh() } }
}
