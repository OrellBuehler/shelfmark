package app.shelfmark.android

import android.graphics.Bitmap
import android.util.Log
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Rule
import org.junit.Test
import java.io.File

@OptIn(ExperimentalTestApi::class)
class ReaderTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()
    private val device = InstrumentationRegistry.getInstrumentation().uiAutomation
    private val output = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")

    @Test
    fun aBookOpensAndTurnsItsPages() {
        device.executeShellCommand("settings put secure immersive_mode_confirmations confirmed").close()
        compose.waitUntilAtLeastOneExists(hasText(TITLE), WAIT)
        shot("1-shelf")
        compose.onNodeWithText(TITLE).performClick()
        showControls()
        shot("2-controls")
        compose.onNodeWithContentDescription("Look").performClick()
        compose.waitUntilAtLeastOneExists(hasText("Sepia"), WAIT)
        compose.onNodeWithText("Sepia").performClick()
        shot("3-look")
        device.executeShellCommand("input keyevent KEYCODE_BACK").close()
        compose.waitUntilDoesNotExist(hasText("Sepia"), WAIT)
        compose.onNodeWithContentDescription("Test page turns").performClick()
        compose.waitUntilAtLeastOneExists(hasText("Pages turned"), TEST)
        shot("4-report")
        compose.onNodeWithText("20").assertExists()
        compose.onNodeWithText("Close").performClick()
        compose.onNodeWithContentDescription("Back to books").performClick()
        compose.waitUntilAtLeastOneExists(hasText("0%"), WAIT)
    }

    private fun showControls() {
        val view = compose.activity.window.decorView
        repeat(10) {
            device.executeShellCommand("input tap ${view.width / 2} ${view.height / 2}").close()
            runCatching {
                compose.waitUntil(3_000) { compose.onAllNodesWithContentDescription("Contents").fetchSemanticsNodes().isNotEmpty() }
                return
            }
        }
        shot("no-controls")
        error("The reader never showed its controls")
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        Thread.sleep(1_000)
        val image = device.takeScreenshot()
        val folder = output ?: return
        File(folder).mkdirs()
        File(folder, "$name.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
        Log.i("ReaderTest", "saved $name")
    }

    private companion object {
        const val TITLE = "Alice's Adventures in Wonderland"
        const val WAIT = 20_000L
        const val TEST = 120_000L
    }
}
