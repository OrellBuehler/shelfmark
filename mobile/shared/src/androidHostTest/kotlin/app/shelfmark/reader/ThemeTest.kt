package app.shelfmark.reader

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

class ThemeTest {
    private val css = File("../../src/app.css").readText()

    private fun palette(selector: String): Palette {
        val block = css.substringAfter("\n$selector {").substringBefore("}")

        fun color(name: String) = ("ff" + block.substringAfter("--$name: #").substringBefore(";")).toLong(16)
        return Palette(
            background = color("sidebar"),
            surface = color("background"),
            ink = color("foreground"),
            muted = color("muted-foreground"),
            line = color("border"),
            accent = color("primary"),
            onAccent = color("primary-foreground"),
            soft = color("soft"),
            softInk = color("soft-foreground"),
        )
    }

    @Test
    fun theColorsAreThoseOfTheWeb() {
        for (theme in Theme.entries) {
            assertEquals(palette("""[data-theme="${theme.id}"]"""), theme.light)
            assertEquals(palette(if (theme == Theme.Spruce) ".dark" else """.dark[data-theme="${theme.id}"]"""), theme.dark)
        }
    }
}
