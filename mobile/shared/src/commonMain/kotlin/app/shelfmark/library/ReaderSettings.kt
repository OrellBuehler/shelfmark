package app.shelfmark.library

import app.shelfmark.api.models.SentSetting
import app.shelfmark.api.models.Setting
import app.shelfmark.reader.Look
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonObject

private const val PREFIX = "reader."
private val parts =
    Json {
        encodeDefaults = true
        ignoreUnknownKeys = true
    }

private fun Look.parts() = parts.encodeToJsonElement(this).jsonObject

@Serializable
data class ReaderSettings(
    val look: Look = Look(),
    val shared: Boolean = true,
    internal val changed: Map<String, Long> = emptyMap(),
) {
    val isStandard get() = look == Look()

    internal fun with(
        look: Look,
        at: Long,
    ): ReaderSettings {
        val before = this.look.parts()
        return copy(
            look = look,
            changed =
                changed +
                    look
                        .parts()
                        .filter { (name, value) -> value != before[name] }
                        .keys
                        .at(at),
        )
    }

    internal fun sharing(
        on: Boolean,
        at: Long,
    ) = copy(shared = on, changed = if (on) look.parts().keys.at(at) else emptyMap())

    internal fun sent() =
        if (shared) {
            look.parts().mapNotNull { (name, value) -> changed[name]?.let { SentSetting(PREFIX + name, value, it) } }
        } else {
            emptyList()
        }

    internal fun following(
        sent: ReaderSettings,
        found: List<Setting>,
    ): ReaderSettings {
        if (!shared) return this
        val waiting = changed.filter { (name, at) -> sent.changed[name] != at }
        val next =
            found.fold(look) { look, (name, value) ->
                val part = name.removePrefix(PREFIX)
                val known = look.parts()
                if (!name.startsWith(PREFIX) || part in waiting || part !in known) return@fold look
                runCatching { parts.decodeFromJsonElement<Look>(JsonObject(known + (part to (value ?: JsonNull)))) }.getOrDefault(look)
            }
        return copy(look = next, changed = waiting)
    }

    private fun Set<String>.at(at: Long) = associateWith { maxOf(at, (changed[it] ?: 0) + 1) }
}
