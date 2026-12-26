package app.shelfmark.library

import app.shelfmark.api.models.Setting
import app.shelfmark.reader.Look
import app.shelfmark.reader.Night
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Typeface
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals

class ReaderSettingsTest {
    private fun ReaderSettings.told() = sent().associate { it.name to it.value.toString() }

    private fun ReaderSettings.answer() = sent().map { Setting(it.name, it.value) }

    @Test
    fun onlyWhatWasChangedIsSent() {
        val phone = ReaderSettings().with(Look(size = 1.2, night = Night(60, 360)), 5)
        assertEquals(mapOf("reader.size" to "1.2", "reader.night" to """{"from":60,"to":360}"""), phone.told())
        assertEquals(listOf(5L, 5L), phone.sent().map { it.at })
        val light = phone.with(phone.look.copy(night = null), 5)
        assertEquals("null", light.told()["reader.night"])
        assertEquals(listOf(5L, 6L), light.sent().map { it.at })
        assertEquals(emptyMap(), light.following(light, light.answer()).told())
    }

    @Test
    fun changesOfTwoPhonesAreMerged() {
        val phone = ReaderSettings().with(Look(size = 1.2), 5)
        val tablet = ReaderSettings().with(Look(font = Typeface.Sans), 6)
        val news = phone.answer() + tablet.answer()
        assertEquals(Look(size = 1.2, font = Typeface.Sans), phone.following(phone, news).look)
        assertEquals(Look(size = 1.2, font = Typeface.Sans), tablet.following(tablet, news).look)

        val later = phone.with(phone.look.copy(size = 1.5), 9)
        val merged = later.following(phone, news)
        assertEquals(Look(size = 1.5, font = Typeface.Sans), merged.look)
        assertEquals(mapOf("reader.size" to "1.5"), merged.told())
    }

    @Test
    fun settingsOfANewerAppAreLeftAlone() {
        val news =
            listOf(
                Setting("reader.paper", JsonPrimitive("Mint")),
                Setting("reader.sparkle", JsonPrimitive(true)),
                Setting("size", JsonPrimitive(2.0)),
                Setting("reader.size", JsonNull),
                Setting("reader.slide", JsonPrimitive(false)),
            )
        val own = ReaderSettings(Look(paper = Paper.Sepia))
        assertEquals(ReaderSettings(Look(paper = Paper.Sepia, slide = false)), own.following(own, news))
    }

    @Test
    fun aPhoneCanKeepItsSettingsToItself() {
        val phone = ReaderSettings().with(Look(size = 1.2), 5).sharing(false, 6)
        assertEquals(emptyMap(), phone.told())
        assertEquals(phone, phone.following(phone, listOf(Setting("reader.size", JsonPrimitive(2.0)))))
        val again = phone.sharing(true, 7).told()
        assertEquals("1.2", again["reader.size"])
        assertEquals("true", again["reader.slide"])
    }
}
