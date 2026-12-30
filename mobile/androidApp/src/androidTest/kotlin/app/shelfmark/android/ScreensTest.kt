package app.shelfmark.android

import android.view.KeyEvent
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.regex.Pattern

class ScreensTest : PhoneTest() {
    @Test
    fun theHomePageLeadsToTheAudiobooks() {
        openLibrary()
        tap(By.text("Home"))
        reach(By.text("Recently added"))
        shot("home-1")
        reach(By.desc("See all: Audiobooks"))
        shot("home-2")
        tap(By.desc("See all: Audiobooks"))
        find(By.text("Songs of the Estuary"))
        assertTrue(device.wait(Until.gone(title), 10_000))
        shot("home-3-audiobooks")
        tap(By.desc("Show as a list"))
        find(By.text("Songs of the Estuary"))
        shot("home-4-list")
        tap(By.desc("Show covers"))
    }

    @Test
    fun highlightsOfAllBooksAreSearched() {
        val quote = By.text("the poor little thing")
        val field = By.clazz("android.widget.EditText")
        openLibrary()
        tap(By.text("Home"))
        reach(By.desc("See all: Highlights"))
        find(quote)
        shot("highlights-1-home")
        tap(By.desc("See all: Highlights"))
        find(By.text("Search highlights and notes"))
        find(quote)
        shot("highlights-2")
        find(field).text = "zeppelin"
        find(By.text("Nothing found."))
        find(field).text = "MIND baby"
        find(quote)
        shot("highlights-3-search")
        tap(quote)
        assertTrue(device.wait(Until.gone(field), 60_000))
        closeGuide()
        shot("highlights-4-book")
        showControls()
        tap(By.desc("Back to books"))
        find(quote)
        device.pressBack()
        tap(By.text("Insights"))
        reach(By.text(Pattern.compile("\\d+ highlights? from \\d+ books?")))
        shot("highlights-5-insights")
    }

    @Test
    fun aSentenceIsFoundInsideTheBooks() {
        openLibrary()
        find(By.clazz("android.widget.EditText")).text = "the tide"
        tap(By.text("Search inside the books"))
        val passage = By.textContains("contemptuous tones")
        find(passage)
        shot("inside-1")
        tap(passage)
        assertTrue(device.wait(Until.gone(passage), 60_000))
        closeGuide()
        shot("inside-2-book")
        showControls()
        find(By.text(Pattern.compile("Page .* 7[34]%")))
        tap(By.desc("Back to books"))

        tap(By.text("Page 2"))
        find(By.desc("Page 2"), 60_000)
        closeGuide()
        shot("inside-3-pdf")
        showControls()
        tap(By.desc("Back to books"))
        find(By.text("Page 2"))
        find(By.clazz("android.widget.EditText")).text = "xyz"
        find(By.textStartsWith("No book has these words"))
        shot("inside-4-nothing")
        tap(By.desc("Go back"))
        tap(By.desc("Clear search"))
    }

    @Test
    fun aBookIsContinuedAndKeptReady() {
        openLibrary()
        server("read")
        start()
        find(By.text("Continue"))
        shot("continue-1")
        tap(By.desc("Continue Alice's Adventures in Wonderland, 40%"))
        assertTrue(device.wait(Until.gone(By.text("Continue")), 60_000))
        closeGuide()
        showControls()
        tap(By.desc("Back to books"))
        find(By.descStartsWith("Continue Alice's Adventures in Wonderland"))

        tap(By.desc("Settings"))
        tap(By.text("Downloads"))
        val saved = By.desc("Remove download of Alice's Adventures in Wonderland")
        find(saved)
        shot("downloads-1")
        tap(saved)
        assertTrue(device.wait(Until.gone(saved), 10_000))
        tap(By.desc("Go back"))
    }

    @Test
    fun colorsAndTheReminderAreChosen() {
        openLibrary()
        tap(By.text("Home"))
        tap(By.desc("Settings"))
        tap(By.text("Appearance"))
        tap(By.text("Mulberry"))
        tap(By.text("Dark"))
        find(By.checked(true).hasDescendant(By.text("Mulberry")))
        shot("theme-1-dark")
        tap(By.text("Light"))
        shot("theme-2-light")
        tap(By.text("Spruce"))
        tap(By.desc("Go back"))

        reach(By.text("Remind me to read"))
        tap(By.text("Remind me to read"))
        val allow = By.text("Allow")
        if (device.wait(Until.hasObject(allow), 10_000)) Thread.sleep(3_000)
        repeat(5) {
            runCatching { device.findObject(allow)?.click() }
            device.wait(Until.gone(allow), 3_000)
        }
        find(By.textStartsWith("At "))
        shot("reminder")
        tap(By.text("Remind me to read"))
        assertTrue(device.wait(Until.gone(By.textStartsWith("At ")), 10_000))
    }

    @Test
    fun theReaderIsSetUp() {
        openLibrary()
        tap(By.text("Home"))
        tap(By.desc("Settings"))
        tap(By.text("Reader"))
        tap(By.text("Black"))
        find(By.checked(true).hasDescendant(By.text("Black")))
        reach(By.text("Large"))
        tap(By.text("Large"))
        shot("reader-1-settings")
        reach(By.text("Page number"))
        tap(By.text("Turn pages with the volume buttons"))
        tap(By.text("Page number"))
        reach(By.text("Back to the defaults"))
        shot("reader-2-settings")
        tap(By.desc("Go back"))
        tap(By.desc("Go back"))

        tap(By.text("Library"))
        openBook()
        val number = By.text(Pattern.compile("\\d+ of \\d+"))
        val before = find(number).text
        repeat(6) {
            device.pressKeyCode(KeyEvent.KEYCODE_VOLUME_DOWN)
            Thread.sleep(500)
        }
        assertNotEquals(before, find(number).text)
        shot("reader-3-page")
        showControls()
        tap(By.desc("Look"))
        reach(By.text("Scroll instead of turning pages"))
        tap(By.text("Scroll instead of turning pages"))
        shot("reader-4-look")
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.text("Slide pages")), 10_000))
        device.click(device.displayWidth / 2, device.displayHeight / 2)
        assertTrue(device.wait(Until.gone(By.desc("Contents")), 10_000))
        device.swipe(device.displayWidth / 2, device.displayHeight * 2 / 3, device.displayWidth / 2, device.displayHeight / 2, 20)
        shot("reader-5-scroll")
        showControls()
        tap(By.desc("Back to books"))
        find(By.textStartsWith("Read on"))
        device.pressBack()

        tap(By.text("Home"))
        tap(By.desc("Settings"))
        tap(By.text("Reader"))
        val defaults = By.text("Back to the defaults")
        reach(defaults)
        tap(defaults)
        assertTrue(device.wait(Until.gone(defaults), 10_000))
    }

    @Test
    fun aBookIsReadAloud() {
        openLibrary()
        openBook()
        showControls()
        val before = find(By.textStartsWith("Page ")).text
        tap(By.text("Read aloud"))
        find(By.desc("Pause"))
        Thread.sleep(5_000)
        find(By.desc("Pause"))
        shot("aloud-1")
        repeat(30) {
            tap(By.desc("Next sentence"))
            Thread.sleep(300)
        }
        assertTrue(device.wait(Until.gone(By.text(before)), 10_000))
        tap(By.desc("Speed 1×"))
        tap(By.text("2×"))
        find(By.desc("Speed 2×"))
        shot("aloud-2-turned")
        tap(By.desc("Speed 2×"))
        tap(By.text("1×"))

        device.pressHome()
        device.openNotification()
        val pause = find(By.pkg("com.android.systemui").desc("Pause"))
        shot("aloud-3-notification")
        pause.click()
        find(By.pkg("com.android.systemui").desc("Play"))
        device.pressBack()
        start()
    }
}
