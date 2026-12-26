package app.shelfmark.android

import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreensTest : PhoneTest() {
    @Test
    fun theHomePageLeadsToTheAudiobooks() {
        openLibrary()
        tap(By.text("Home"))
        find(By.text("Recently added"))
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
        device.wait(Until.hasObject(allow), 10_000)
        for (attempt in 1..5) {
            Thread.sleep(1_500)
            runCatching { device.findObject(allow)?.click() }
            if (device.wait(Until.gone(allow), 3_000)) break
        }
        find(By.textStartsWith("At "))
        shot("reminder")
        tap(By.text("Remind me to read"))
        assertTrue(device.wait(Until.gone(By.textStartsWith("At ")), 10_000))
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
