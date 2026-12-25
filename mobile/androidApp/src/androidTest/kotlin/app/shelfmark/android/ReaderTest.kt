package app.shelfmark.android

import android.content.Intent
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.MotionEvent
import androidx.core.content.FileProvider
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.regex.Pattern

class ReaderTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val title = By.text("Alice's Adventures in Wonderland")

    @Test
    fun readiumTurnsPages() = readWith("Readium")

    @Test
    fun rustTurnsPages() = readWith("Rust")

    @Test
    fun aBookIsFoundAndOpensWithoutAConnection() {
        openLibrary()
        shot("library-1")
        find(By.text("Browse")).click()
        find(By.text("Ines Albrecht"))
        shot("library-2-browse")
        find(By.text("Saved")).click()
        find(By.text("By the coast")).click()
        find(By.text("The Salt Road"))
        assertTrue(device.wait(Until.gone(title), 10_000))
        shot("library-3-saved")
        find(By.desc("Show all books")).click()
        find(title)
        find(By.clazz("android.widget.EditText")).text = "zund"
        find(By.text("Émile und die Brücke"))
        assertTrue(device.wait(Until.gone(title), 10_000))
        shot("library-4-search")
        find(By.desc("Clear search")).click()
        find(By.text("Statistics")).click()
        find(By.text("Time read"))
        shot("library-5-stats")
        find(By.text("Edit goals")).click()
        find(By.desc("More: Pages a day")).click()
        shot("library-5-goals")
        find(By.text("Save")).click()
        find(By.text("of 20 pages"))
        words()
        discover()
        devices()
        find(By.text("Library")).click()
        server("read")
        find(title).click()
        find(By.textStartsWith("Alice follows"))
        find(By.text("Read on, 40%"))
        find(By.text("Last read on Firefox on Linux"))
        shot("library-5-book")
        find(By.text("Want to read")).click()
        find(By.desc("4 stars")).click()
        find(By.text("Want to read").checked(true))
        shot("library-5-rated")
        find(By.text("Reading")).click()
        if (device.wait(Until.hasObject(By.text("Download")), 2_000)) find(By.text("Download")).click()
        find(By.text("Remove download"))
        device.swipe(device.displayWidth / 2, device.displayHeight * 3 / 4, device.displayWidth / 2, device.displayHeight / 4, 20)
        find(By.text("Send")).click()
        find(By.text("Waiting for the next sync"))
        shot("library-5-send")

        server("offline")
        start()
        find(By.textStartsWith("No connection"))
        shot("library-6-offline")
        openBook()
        find(By.text("Continued from Firefox on Linux"))
        shot("library-7-continued")
        showControls()
        server("online")
    }

    @Test
    fun pdfsAndComicsAreRead() {
        openLibrary()
        openBook("Harbour Walks", "harbour", "Read on, 25%")
        find(By.desc("Page 3"))
        find(By.text("Continued from Firefox on Linux"))
        shot("pdf-1")
        device.click(device.displayWidth * 9 / 10, device.displayHeight / 2)
        find(By.desc("Page 4"))
        showControls()
        find(By.text("Page 4 of 12 · 33%"))
        find(By.desc("Bookmark")).click()
        find(By.desc("Remove bookmark"))
        skim("pdf-2-skim")
        find(By.desc("Look")).click()
        find(By.text("Dark")).click()
        assertFalse(device.hasObject(By.text("Text size")))
        shot("pdf-3-look")
        device.pressBack()
        find(By.desc("Contents")).click()
        find(By.text("Along the Breakwater"))
        shot("pdf-4-contents")
        find(By.text("Highlights")).click()
        shot("pdf-5-bookmarks")
        find(By.clazz("android.widget.EditText")).text = "both lights"
        find(By.textContains("both lights"))
        shot("pdf-6-found")
        find(By.textContains("both lights")).click()
        Thread.sleep(3_000)
        shot("pdf-7-match")
        showControls()
        find(By.desc("Contents")).click()
        find(By.desc("Clear search")).click()
        find(By.text("Contents")).click()
        find(By.text("Along the Breakwater")).click()
        find(By.desc("Page 5"))
        repeat(2) {
            device.click(device.displayWidth * 9 / 10, device.displayHeight / 2)
            Thread.sleep(1_000)
        }
        find(By.desc("Page 7"))
        shot("pdf-8-turned")
        find(By.desc("Page 7")).pinchOpen(0.5f)
        Thread.sleep(2_000)
        shot("pdf-9-zoom")
        device.click(device.displayWidth * 9 / 10, device.displayHeight / 2)
        find(By.desc("Page 8"))
        showControls()
        find(By.desc("Back to books")).click()
        find(By.text("Read on, 67%"))
        device.pressBack()

        openBook("The Lighthouse Cat", "lighthouse", "Read")
        find(By.desc("Page 1"))
        repeat(4) {
            device.click(device.displayWidth * 9 / 10, device.displayHeight / 2)
            Thread.sleep(1_000)
        }
        find(By.desc("Page 5"))
        shot("comic-1")
        device.swipe(device.displayWidth * 4 / 5, device.displayHeight / 2, device.displayWidth / 5, device.displayHeight / 2, 10)
        find(By.desc("Page 6"))
        showControls()
        find(By.text("Page 6 of 8 · 75%"))
        shot("comic-2-controls")
        find(By.desc("Look")).click()
        find(By.text("Auto")).click()
        device.pressBack()
        find(By.desc("Back to books")).click()
        find(By.text("Read on, 75%"))
    }

    @Test
    fun anAudiobookPlaysOnTheLockScreen() {
        openLibrary()
        find(By.text("Audiobooks")).click()
        find(By.text("Songs of the Estuary")).click()
        find(By.text("Listen on, 1 min left")).click()
        find(By.desc("Pause"))
        shot("audio-1-book")
        find(By.text("Songs of the Estuary 1")).click()
        find(By.desc("Speed 1×")).click()
        find(By.text("3×")).click()
        find(By.text("Songs of the Estuary 2"))
        shot("audio-2-player")
        find(By.desc("Contents")).click()
        find(By.text("Songs of the Estuary 1")).click()
        find(By.desc("Speed 3×")).click()
        find(By.text("1×")).click()
        device.sleep()
        device.wakeUp()
        shot("audio-3-locked")
        device.executeShellCommand("wm dismiss-keyguard")
        device.openNotification()
        val pause = find(By.pkg("com.android.systemui").desc("Pause"))
        shot("audio-4-notification")
        pause.click()
        find(By.pkg("com.android.systemui").desc("Play"))
        device.pressBack()
        find(By.pkg("app.shelfmark.android").desc("Play"))
        find(By.desc("Close")).click()
        find(By.textStartsWith("Download audiobook")).click()
        find(By.text("Remove download"))
        find(By.desc("Stop listening")).click()

        server("offline")
        find(By.textStartsWith("Listen")).click()
        find(By.desc("Pause")).click()
        find(By.desc("Play"))
        shot("audio-5-offline")
        server("online")
    }

    @Test
    fun aBookIsEditedAddedAndDeleted() {
        openLibrary()
        find(By.clazz("android.widget.EditText")).text = "almanac"
        find(By.text("A Distant Almanac")).click()
        find(By.desc("Edit")).click()
        find(By.text("Find details online")).click()
        find(By.text("The Almanac of Distant Places"))
        shot("edit-1-matches")
        find(By.text("Marek Lund & Ada Birk")).click()
        find(By.text("Kittiwake Press"))
        shot("edit-2-offers")
        find(By.text("Use 7 details")).click()
        find(By.text("Edit book"))
        shot("edit-3-form")
        find(By.text("Save")).click()
        find(By.textStartsWith("2004 · Kittiwake Press"))
        shot("edit-4-saved")

        share("Tom & Huck.epub")
        find(By.text("1 book added"))
        shot("edit-5-added")
        find(By.text("Tom & Huck.epub")).click()
        find(By.text("Tom & Huck"))
        find(By.desc("Edit")).click()
        find(By.text("Find details online"))
        val delete = By.text("Delete book")
        repeat(8) {
            if (!device.hasObject(delete)) {
                device.swipe(device.displayWidth / 2, device.displayHeight * 3 / 4, device.displayWidth / 2, device.displayHeight / 4, 20)
                Thread.sleep(1_000)
            }
        }
        shot("edit-6-delete")
        find(delete).click()
        find(By.text("Delete")).click()
        find(By.desc("Clear search")).click()
        find(title)
        assertFalse(device.hasObject(By.text("Tom & Huck")))
    }

    private fun share(name: String) {
        val app = instrumentation.targetContext
        val file = app.cacheDir.resolve("shared/$name")
        file.parentFile?.mkdirs()
        file.writeText("words")
        val address = FileProvider.getUriForFile(app, "${app.packageName}.files", file)
        val send = Intent(Intent.ACTION_SEND, null, app, MainActivity::class.java).setType("application/epub+zip")
        send.putExtra(Intent.EXTRA_STREAM, address)
        app.startActivity(send.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun words() {
        find(By.text("Words")).click()
        find(By.text("hookah")).click()
        find(By.text("Open book"))
        shot("words-1")
        find(By.textStartsWith("Practise ")).click()
        find(By.text("Forgot"))
        shot("words-2-practice")
        generateSequence { device.wait(Until.findObject(By.text("Got it")), 3_000) }.forEach {
            it.click()
            Thread.sleep(1_000)
        }
        find(By.textStartsWith("Nothing to practise now"))
        find(By.desc("Go back")).click()
        find(By.text("Discover"))
    }

    private fun discover() {
        find(By.text("Discover")).click()
        find(By.text("Next in your series"))
        find(By.text("Through the Looking-Glass"))
        shot("discover-1")
        find(By.text("Wishlist")).click()
        find(By.text("Glass Harbour")).click()
        find(By.textContains("lighthouse"))
        shot("discover-2-tip")
        find(By.text("Not interested")).click()
        find(By.text("Suggest again"))
        device.pressBack()
        find(By.textStartsWith("These are left out"))
        shot("discover-3-wishlist")
        val search = find(By.clazz("android.widget.EditText"))
        search.click()
        search.text = "carroll"
        device.pressEnter()
        assertTrue(device.wait(Until.gone(By.text("Wishlist")), 10_000))
        shot("discover-4-search")
        find(By.text("Through the Looking-Glass")).click()
        find(By.text("Add to library")).click()
        find(By.text("Show in your library")).click()
        find(By.textStartsWith("Alice follows"))
        device.pressBack()
        find(By.text("Through the Looking-Glass"))
    }

    private fun devices() {
        find(By.text("Devices")).click()
        find(By.text("Paperwhite"))
        shot("devices-1")
        find(By.text("Don't send")).click()
        assertTrue(device.wait(Until.gone(By.text("Don't send")), 10_000))
        find(By.text("2 files on the device")).click()
        find(By.text("washing-machine.pdf")).click()
        find(By.text("Remove (1)")).click()
        find(By.text("Remove washing-machine.pdf?"))
        shot("devices-2-remove")
        find(By.text("Remove")).click()
        find(By.text("Will be removed at the next sync"))
        shot("devices-3-files")
        find(By.desc("Go back")).click()
        find(By.text("Paperwhite"))
    }

    private fun readWith(engine: String) {
        openLibrary()
        openBook()
        choose(engine)
        if (engine == "Readium") find(By.clazz("android.webkit.WebView"))
        showControls()
        shot("$engine-2-controls")
        find(By.desc("Look")).click()
        find(By.text("Sepia")).click()
        find(By.text("1.5")).click()
        shot("$engine-3-look")
        find(By.text("Test page turns")).click()
        Thread.sleep(40_000)
        find(By.text("Pages turned"), 120_000)
        shot("$engine-4-report")
        val report = device.findObjects(By.textContains("")).map { it.text }
        Log.i("ReaderTest", "$engine $report")
        assertTrue("$report", "20" in report)
        find(By.text("Close")).click()
        find(By.desc("Contents")).click()
        find(By.textStartsWith("CHAPTER IX.")).click()
        device.wait(Until.gone(By.textStartsWith("CHAPTER X.")), 10_000)
        shot("$engine-5-chapter")
        showControls()
        find(By.textContains(" of 200"))
        find(By.desc("Reading timer")).click()
        find(By.text("End of chapter")).click()
        find(By.textStartsWith("Back to page"))
        shot("$engine-6-controls")
        skim("$engine-7-skim")
        find(By.desc("Contents")).click()
        find(By.clazz("android.widget.EditText")).text = "gryphon"
        find(By.textContains("upon a Gryphon"))
        shot("$engine-8-found")
        find(By.textContains("upon a Gryphon")).click()
        Thread.sleep(3_000)
        shot("$engine-9-match")
        highlight(engine)
        leaveOut(engine)
        turnByItself(engine)
        find(By.desc("Back to books")).click()
        find(By.textStartsWith("Read on"))
        shot("$engine-98-progress")
        device.pressBack()
        find(By.text("Statistics")).click()
        find(By.textContains(" words looked up")).click()
        find(By.text("hookah"))
        shot("$engine-99-words")
    }

    private fun highlight(engine: String) {
        val x = device.displayWidth / 2
        val y = listOf(0.35, 0.3, 0.4, 0.25).map { (device.displayHeight * it).toInt() }.first { holds(x, it) }
        shot("$engine-92-selected")
        find(By.text("Look up")).click()
        device.wait(Until.gone(By.desc("Green")), 10_000)
        shot("$engine-92-look-up")
        device.pressBack()
        find(By.desc("Green")).click()
        assertTrue(device.wait(Until.gone(By.desc("Green")), 10_000))
        Thread.sleep(2_000)
        shot("$engine-93-highlight")
        device.click(x, y)
        find(By.text("Remove"))
        find(By.text("Share")).click()
        find(By.text("Picture"))
        shot("$engine-93-share")
        device.pressBack()
        device.wait(Until.gone(By.text("Picture")), 10_000)
        find(By.clazz("android.widget.EditText")).text = "Ask the Gryphon"
        shot("$engine-94-note")
        find(By.text("Done")).click()
        device.wait(Until.gone(By.text("Remove")), 10_000)
        showControls()
        find(By.desc("Bookmark")).click()
        find(By.desc("Remove bookmark"))
        find(By.desc("Contents")).click()
        find(By.desc("Clear search")).click()
        find(By.text("Highlights")).click()
        find(By.text("Ask the Gryphon"))
        find(By.text("Mind the baby."))
        shot("$engine-95-highlights")
        find(By.text("Ask the Gryphon")).click()
        device.wait(Until.gone(By.text("Highlights")), 10_000)
    }

    private fun leaveOut(engine: String) {
        showControls()
        find(By.desc("Contents")).click()
        find(By.text("Leave sections out")).click()
        find(By.textStartsWith("CHAPTER XII.")).click()
        shot("$engine-96-sections")
        find(By.text("Done")).click()
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.textStartsWith("CHAPTER XII.")), 10_000))
        find(By.text(Pattern.compile("Page \\d+ of 1\\d\\d .*")))
    }

    private fun turnByItself(engine: String) {
        val before = find(By.textStartsWith("Page ")).text
        find(By.desc("Reading timer")).click()
        find(By.text("15 s"))
        shot("$engine-97-timer")
        find(By.text("15 s")).click()
        Thread.sleep(50_000)
        showControls()
        shot("$engine-97-turned")
        assertNotEquals(before, find(By.textStartsWith("Page ")).text)
    }

    private fun holds(
        x: Int,
        y: Int,
    ): Boolean {
        device.swipe(x, y, x, y, 200)
        return device.wait(Until.hasObject(By.desc("Green")), 5_000)
    }

    private fun skim(name: String) {
        val slider = find(By.desc("Place in the book")).visibleBounds
        val start = SystemClock.uptimeMillis()

        fun touch(
            action: Int,
            part: Double,
        ) {
            val x = slider.left + slider.width() * part
            val event = MotionEvent.obtain(start, SystemClock.uptimeMillis(), action, x.toFloat(), slider.exactCenterY(), 0)
            event.source = InputDevice.SOURCE_TOUCHSCREEN
            instrumentation.uiAutomation.injectInputEvent(event, true)
        }
        touch(MotionEvent.ACTION_DOWN, 0.2)
        for (step in 3..15) touch(MotionEvent.ACTION_MOVE, step / 20.0)
        Thread.sleep(5_000)
        shot(name)
        touch(MotionEvent.ACTION_UP, 0.75)
    }

    private fun openLibrary() {
        server("online")
        start()
        if (device.wait(Until.findObject(title), 10_000) == null) signIn()
        find(title)
    }

    private fun openBook(
        title: String,
        search: String,
        read: String,
    ) {
        find(By.clazz("android.widget.EditText")).text = search
        find(By.text(title)).click()
        find(By.text(read)).click()
        assertTrue(device.wait(Until.gone(By.text("Nora Feld")), 60_000))
    }

    private fun openBook() {
        find(title).click()
        find(By.textStartsWith("Read")).click()
        assertTrue(device.wait(Until.gone(By.text("Lewis Carroll")), 60_000))
    }

    private fun start() {
        val app = instrumentation.targetContext
        val flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK
        app.startActivity(Intent(app, MainActivity::class.java).addFlags(flags))
    }

    private fun signIn() {
        find(By.text("Sign in"))
        device.findObjects(By.clazz("android.widget.EditText")).zip(listOf(SERVER, "admin", "correct horse")).forEach { (field, text) ->
            field.text = text
        }
        shot("0-sign-in")
        find(By.text("Sign in").enabled(true)).click()
    }

    private fun server(state: String) {
        val answer =
            generateSequence {
                runCatching { (URL("$SERVER/$state").openConnection() as HttpURLConnection).responseCode }
                    .onFailure { SystemClock.sleep(1_000) }
                    .getOrDefault(0)
            }.take(60).firstOrNull { it != 0 }
        assertEquals(204, answer)
    }

    private fun choose(engine: String) {
        showControls()
        find(By.desc("Look")).click()
        find(By.text(engine)).click()
        if (!device.wait(Until.gone(By.text("Text size")), 5_000)) device.pressBack()
        device.wait(Until.gone(By.desc("Contents")), 5_000)
    }

    private fun showControls() {
        repeat(10) {
            if (device.hasObject(By.desc("Contents"))) return
            device.click(device.displayWidth / 2, device.displayHeight / 2)
            if (device.wait(Until.hasObject(By.desc("Contents")), 3_000)) return
        }
        shot("no-controls")
        error("The reader never showed its controls")
    }

    private fun find(
        what: BySelector,
        wait: Long = 30_000,
    ): UiObject2 {
        val end = SystemClock.uptimeMillis() + wait
        while (SystemClock.uptimeMillis() < end) {
            device.wait(Until.findObject(what), 1_000)?.let { return it }
            device.findObject(By.res("android:id/aerr_wait"))?.click()
        }
        shot("missing")
        error("$what did not appear")
    }

    private fun shot(name: String) {
        Thread.sleep(1_000)
        val folder = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir") ?: return
        File(folder).mkdirs()
        device.takeScreenshot(File(folder, "$name.png"))
    }

    private companion object {
        const val SERVER = "http://10.0.2.2:8765"
    }
}
