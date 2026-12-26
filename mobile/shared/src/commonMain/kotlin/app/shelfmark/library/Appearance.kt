package app.shelfmark.library

import app.shelfmark.reader.Theme
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

enum class Brightness(
    val label: String,
    internal val id: String,
) {
    Phone("Same as the phone", "system"),
    Light("Light", "light"),
    Dark("Dark", "dark"),
}

@Serializable
data class Appearance(
    val theme: Theme = Theme.Spruce,
    val brightness: Brightness = Brightness.Phone,
    val shared: Boolean = true,
    internal val waiting: Boolean = false,
) {
    internal fun sent(before: JsonObject?) =
        JsonObject(before.orEmpty() + mapOf("theme" to JsonPrimitive(theme.id), "mode" to JsonPrimitive(brightness.id)))

    internal fun following(answer: JsonObject) =
        copy(
            theme = Theme.entries.find { JsonPrimitive(it.id) == answer["theme"] } ?: theme,
            brightness = Brightness.entries.find { JsonPrimitive(it.id) == answer["mode"] } ?: brightness,
        )
}
