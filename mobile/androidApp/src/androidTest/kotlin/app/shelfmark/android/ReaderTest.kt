package app.shelfmark.android

import android.content.Intent
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.WindowInsets
import android.view.WindowManager
import androidx.core.content.FileProvider
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.regex.Pattern

class ReaderTest : PhoneTest() {
    @Test
    fun aBookIsFoundAndOpensWithoutAConnection() {
        openLibrary()
        shot("library-1")
        tap(By.text("Authors"))
        find(By.text("Ines Albrecht"))
        shot("library-2-browse")
        tap(By.text("Saved"))
        tap(By.text("By the coast"))
        find(By.text("The Salt Road"))
        assertTrue(device.wait(Until.gone(title), 10_000))
        shot("library-3-saved")
        tap(By.desc("Go back"))
        find(By.text("By the coast"))
        tap(By.desc("Go back"))
        find(title)
        assertTrue(device.wait(Until.gone(By.text("By the coast")), 10_000))
        find(By.clazz("android.widget.EditText")).text = "zund"
        find(By.text("Émile und die Brücke"))
        find(By.text("Jürg Zünd"))
        assertTrue(device.wait(Until.gone(title), 10_000))
        shot("library-4-search")
        tap(By.desc("Clear search"))
        tap(By.text("Insights"))
        find(By.text("Week"))
        shot("library-5-insights")
        tap(By.text("Year"))
        shot("library-5-insights-year")
        tap(By.text("Edit goals"))
        tap(By.desc("More: Pages a day"))
        shot("library-5-goals")
        tap(By.text("Save"))
        find(By.text("of 20 pages"))
        words()
        discover()
        devices()
        tap(By.text("Library"))
        server("read")
        tap(title)
        find(By.text("Read on, 40%"))
        find(By.textStartsWith("Last read on Firefox on Linux"))
        find(By.textStartsWith("Alice follows"))
        shot("library-5-book")
        tap(By.text("Want to read"))
        tap(By.desc("4 stars"))
        find(By.checked(true).hasDescendant(By.text("Want to read")))
        shot("library-5-rated")
        tap(By.text("Reading"))
        reach(By.text("Ebook"))
        if (device.wait(Until.hasObject(By.desc("Download")), 2_000)) tap(By.desc("Download"))
        find(By.text("Remove download"))
        reach(By.text("Send"))
        tap(By.text("Send"))
        find(By.text("Waiting for the next sync"))
        shot("library-5-send")

        server("offline")
        start()
        find(By.textStartsWith("No connection"))
        shot("library-6-offline")
        tap(By.text("Library"))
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
        tap(By.desc("Bookmark"))
        find(By.desc("Remove bookmark"))
        skim("pdf-2-skim")
        tap(By.desc("Look at other pages"))
        lookAhead("pdf-2-flip")
        tap(By.desc("Close the page previews"))
        tap(By.desc("Look"))
        tap(By.text("Dark"))
        assertFalse(device.hasObject(By.text("Text size")))
        shot("pdf-3-look")
        device.pressBack()
        tap(By.desc("Contents"))
        find(By.text("Along the Breakwater"))
        shot("pdf-4-contents")
        tap(By.text("Highlights"))
        shot("pdf-5-bookmarks")
        find(By.clazz("android.widget.EditText")).text = "both lights"
        find(By.textContains("both lights"))
        shot("pdf-6-found")
        tap(By.textContains("bench stands"))
        Thread.sleep(3_000)
        shot("pdf-7-match")
        showControls()
        tap(By.desc("Contents"))
        tap(By.desc("Clear search"))
        tap(By.text("Contents"))
        tap(By.text("Along the Breakwater"))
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
        tap(By.desc("Back to books"))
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
        tap(By.desc("Look at other pages"))
        lookAhead("comic-3-flip")
        tap(By.desc("Close the page previews"))
        tap(By.desc("Look"))
        tap(By.text("Auto"))
        device.pressBack()
        tap(By.desc("Back to books"))
        find(By.text("Read on, 75%"))
    }

    @Test
    fun notesAndOtherPagesAreSeenInPlace() {
        openLibrary()
        openBook("The Salt Road", "salt", "Read", "Ines Albrecht")
        openNote()
        shot("note-1")
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.text("Go to the note")), 10_000))
        openNote()
        tap(By.text("Go to the note"))
        find(By.descContains(NOTE).clazz("android.view.View"))
        shot("note-2-end")
        showControls()
        tap(By.textStartsWith("Back to"))
        find(By.descContains("began with a footnote"))

        showControls()
        val start = find(By.textStartsWith("Page ")).text
        tap(By.desc("Look at other pages"))
        lookAhead("flip-1")
        tap(By.textStartsWith("Back to"))
        assertTrue(device.wait(Until.gone(By.desc("Contents")), 10_000))
        val (x, y) = device.displayWidth / 2 to device.displayHeight
        device.swipe(x, y * 3 / 4, x, y / 2, 20)
        lookAhead("flip-2")
        device.click(x, y / 2)
        assertTrue(device.wait(Until.gone(By.desc("Contents")), 10_000))
        shot("flip-3-opened")
        showControls()
        val opened = find(By.textStartsWith("Page ")).text
        assertNotEquals(start, opened)
        tap(By.desc("Look at other pages"))
        val middle = find(By.desc(opened.substringBefore(" of"))).visibleCenter.x
        assertEquals(x.toFloat(), middle.toFloat(), 40f)
        shot("flip-3-again")
        tap(By.desc("Close the page previews"))
        tap(By.textStartsWith("Back to"))

        showControls()
        scroll()
        openNote()
        shot("note-3-scrolling")
        device.pressBack()
        showControls()
        tap(By.desc("Look at other pages"))
        lookAhead("flip-4-scrolling")
        tap(By.desc("Close the page previews"))
        assertTrue(device.wait(Until.gone(By.desc("Close the page previews")), 10_000))
        scroll()
    }

    private fun openNote() {
        val note = By.text("Go to the note")
        val app = instrumentation.targetContext
        val density = app.resources.displayMetrics.density
        val insets = app.getSystemService(WindowManager::class.java).maximumWindowMetrics.windowInsets
        val top = insets.getInsetsIgnoringVisibility(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()).top
        for (x in listOf(237, 225, 249, 213, 261)) {
            device.click((x * density).toInt(), (top + 168 * density).toInt())
            if (device.wait(Until.hasObject(note), 3_000)) break
        }
        find(note)
        find(By.desc(NOTE))
    }

    private fun lookAhead(name: String) {
        find(By.desc("Close the page previews"))
        shot(name)
        repeat(3) {
            device.swipe(
                device.displayWidth * 4 / 5,
                device.displayHeight * 2 / 5,
                device.displayWidth / 5,
                device.displayHeight * 2 / 5,
                10,
            )
            Thread.sleep(1_000)
        }
        find(By.textStartsWith("Back to"))
        shot("$name-ahead")
    }

    private fun scroll() {
        tap(By.desc("Look"))
        reach(By.text("Scroll instead of turning pages"))
        tap(By.text("Scroll instead of turning pages"))
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.text("Scroll instead of turning pages")), 10_000))
    }

    @Test
    fun anAudiobookPlaysOnTheLockScreen() {
        openLibrary()
        tap(By.text("Audiobooks"))
        tap(By.text("Songs of the Estuary"))
        tap(By.text("Listen on, 1 min left"))
        find(By.desc("Pause"))
        shot("audio-1-book")
        tap(By.text("Songs of the Estuary 1"))
        tap(By.desc("Speed 1×"))
        tap(By.text("3×"))
        find(By.text("Songs of the Estuary 2"))
        shot("audio-2-player")
        tap(By.desc("Contents"))
        tap(By.text("Songs of the Estuary 1"))
        tap(By.desc("Speed 3×"))
        tap(By.text("1×"))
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
        tap(By.desc("Previous chapter"))
        tap(By.desc("Bookmarks"))
        tap(By.text("Add bookmark"))
        find(By.desc("Remove bookmark at 0:00"))
        shot("audio-4-bookmarks")
        tap(By.desc("Remove bookmark at 0:00"))
        assertTrue(device.wait(Until.gone(By.desc("Remove bookmark at 0:00")), 10_000))
        tap(By.text("0:20"))
        assertTrue(device.wait(Until.gone(By.text("Add bookmark")), 10_000))
        find(By.text("0:20"))
        tap(By.desc("Close"))
        reach(By.descStartsWith("Download audiobook"))
        tap(By.descStartsWith("Download audiobook"))
        find(By.text("Remove download"))
        tap(By.desc("Stop listening"))

        server("offline")
        tap(By.textStartsWith("Listen"))
        tap(By.desc("Pause"))
        find(By.desc("Play"))
        shot("audio-5-offline")
        server("online")
    }

    @Test
    fun aBookIsEditedAddedAndDeleted() {
        openLibrary()
        find(By.clazz("android.widget.EditText")).text = "almanac"
        tap(By.text("A Distant Almanac"))
        tap(By.desc("Edit"))
        tap(By.text("Find details online"))
        find(By.text("The Almanac of Distant Places"))
        shot("edit-1-matches")
        tap(By.text("Marek Lund & Ada Birk"))
        find(By.text("Kittiwake Press"))
        shot("edit-2-offers")
        tap(By.text("Use 7 details"))
        find(By.text("Edit book"))
        shot("edit-3-form")
        tap(By.text("Save"))
        reach(By.text("Kittiwake Press"))
        shot("edit-4-saved")

        share("Tom & Huck.epub")
        find(By.text("1 book added"))
        shot("edit-5-added")
        tap(By.text("Tom & Huck.epub"))
        find(By.text("Tom & Huck"))
        tap(By.desc("Edit"))
        find(By.text("Find details online"))
        reach(By.text("Delete book"))
        shot("edit-6-delete")
        tap(By.text("Delete book"))
        tap(By.text("Delete"))
        find(By.text("A Distant Almanac"))
        device.pressBack()
        tap(By.desc("Clear search"))
        find(title)
        assertFalse(device.hasObject(By.text("Tom & Huck")))
    }

    @Test
    fun theServerIsManaged() {
        openLibrary()
        tap(By.text("Home"))
        tap(By.desc("Settings"))
        reach(By.textStartsWith("Your server is older than the app"))
        find(By.text("1.0.0"))
        shot("settings-0-versions")
        tap(By.text("Users"))
        find(By.text("Member · Disabled"))
        tap(By.text("Can sign in"))
        find(By.text("Member"))
        tap(By.desc("Add a user"))
        find(By.text("Repeat password"))
        val words = listOf("noah", "a longer password", "a longer password")
        device.findObjects(By.clazz("android.widget.EditText")).zip(words).forEach { (field, text) -> field.text = text }
        tap(By.text("Save").enabled(true))
        find(By.text("noah"))
        shot("settings-1-users")
        tap(By.desc("Go back"))

        tap(By.text("Audiobook folders"))
        tap(By.desc("Add a folder"))
        tap(By.text("Use an existing folder"))
        tap(By.text("/srv/media"))
        find(By.text("Use this folder"))
        shot("settings-2-folder")
        tap(By.text("Use this folder"))
        find(By.text("2 audiobooks, 1 new"))
        shot("settings-3-folders")
        tap(By.desc("Go back"))

        tap(By.text("Audible"))
        tap(By.text("Sign in"))
        find(By.text("www.amazon.com"))
        shot("settings-4-sign-in")
        tap(By.desc("Cancel"))
        find(By.text("Sign in"))
        server("connect")
        tap(By.desc("Go back"))
        tap(By.text("Audible"))
        tap(By.text("Sync now"))
        tap(By.text("Add audiobooks (2)"))
        find(By.text("The Winter Ferry"))
        tap(By.text("Add"))
        find(By.text("1 audiobook added to your library"))
        shot("settings-5-audible")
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
        reach(By.text("Words"))
        tap(By.text("Words"))
        tap(By.text("hookah"))
        find(By.text("Open book"))
        shot("words-1")
        tap(By.textStartsWith("Practise "))
        find(By.text("Forgot"))
        shot("words-2-practice")
        val done = By.textStartsWith("Nothing to practise now")
        for (card in 1..10) {
            runCatching { device.findObject(By.text("Got it"))?.click() }
            if (device.wait(Until.hasObject(done), 3_000)) break
        }
        find(done)
        tap(By.desc("Go back"))
        find(By.text("Discover"))
    }

    private fun discover() {
        tap(By.text("Discover"))
        find(By.text("Next in your series"))
        find(By.text("Through the Looking-Glass"))
        shot("discover-1")
        tap(By.text("Wishlist"))
        tap(By.text("Glass Harbour"))
        find(By.textContains("lighthouse"))
        shot("discover-2-tip")
        tap(By.text("Not interested"))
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
        tap(By.text("Through the Looking-Glass"))
        tap(By.text("Add to library"))
        tap(By.text("Show in your library"))
        find(title)
        device.pressBack()
        find(By.text("Through the Looking-Glass"))
    }

    private fun devices() {
        tap(By.text("Devices"))
        find(By.text("Paperwhite"))
        shot("devices-1")
        tap(By.text("Don't send"))
        assertTrue(device.wait(Until.gone(By.text("Don't send")), 10_000))
        tap(By.text("2 files on the device"))
        tap(By.text("washing-machine.pdf"))
        tap(By.text("Remove (1)"))
        find(By.text("Remove washing-machine.pdf?"))
        shot("devices-2-remove")
        tap(By.text("Remove"))
        find(By.text("Will be removed at the next sync"))
        shot("devices-3-files")
        tap(By.desc("Go back"))
        tap(By.text("Show all 3 sent books"))
        find(By.text("The Salt Road"))
        shot("devices-4-sent")
        find(By.clazz("android.widget.EditText")).text = "albrecht orchard"
        assertTrue(device.wait(Until.gone(By.text("The Salt Road")), 10_000))
        find(By.text("The Quiet Orchard"))
        shot("devices-5-sent-search")
        tap(By.desc("Go back"))
        find(By.text("Paperwhite"))
    }

    @Test
    fun aBookIsRead() {
        openLibrary()
        openBook()
        showControls()
        shot("read-2-controls")
        tap(By.desc("Look"))
        tap(By.text("Sepia"))
        reach(By.text("1.5"))
        tap(By.text("1.5"))
        shot("read-3-look")
        device.pressBack()
        device.wait(Until.gone(By.text("Text size")), 10_000)
        turnPages()
        tap(By.desc("Contents"))
        tap(By.textStartsWith("CHAPTER IX."))
        device.wait(Until.gone(By.textStartsWith("CHAPTER X.")), 10_000)
        shot("read-5-chapter")
        showControls()
        if (!device.wait(Until.hasObject(By.textContains(" of 200")), 5_000)) count(true, "read-5-sections")
        find(By.textContains(" of 200"))
        tap(By.desc("Reading timer"))
        tap(By.text("End of chapter"))
        find(By.textStartsWith("Back to page"))
        shot("read-6-controls")
        skim("read-7-skim")
        tap(By.desc("Contents"))
        find(By.clazz("android.widget.EditText")).text = "gryphon"
        find(By.textContains("upon a Gryphon"))
        shot("read-8-found")
        tap(By.textContains("upon a Gryphon"))
        Thread.sleep(3_000)
        shot("read-9-match")
        highlight()
        showControls()
        count(false, "read-96-sections")
        find(By.text(Pattern.compile("Page \\d+ of 1\\d\\d .*")))
        turnByItself()
        tap(By.desc("Back to books"))
        find(By.textStartsWith("Read on"))
        shot("read-98-progress")
        device.pressBack()
        tap(By.text("Insights"))
        reach(By.textContains(" words looked up"))
        tap(By.textContains(" words looked up"))
        find(By.text("hookah"))
        shot("read-99-words")
    }

    private fun turnPages() {
        val start = page()
        val (left, right) = listOf(0.1, 0.9).map { (device.displayWidth * it).toInt() }
        assertNotEquals(start, page(after = right))
        assertEquals(start, page(after = left))
        turnOnBothEdges()
        shot("read-4-edges")
        assertNotEquals(start, page(after = left))
        turnOnBothEdges()
    }

    private fun turnOnBothEdges() {
        tap(By.desc("Look"))
        reach(By.text("Next page on both edges"))
        tap(By.text("Next page on both edges"))
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.text("Next page on both edges")), 10_000))
    }

    private fun page(after: Int? = null): String {
        if (after != null) {
            device.click(device.displayWidth / 2, device.displayHeight / 2)
            assertTrue(device.wait(Until.gone(By.desc("Contents")), 10_000))
            repeat(8) { device.click(after, device.displayHeight / 2) }
            Thread.sleep(2_000)
        }
        showControls()
        return find(By.textStartsWith("Page ")).text
    }

    private fun highlight() {
        val x = device.displayWidth / 2
        val y = listOf(0.35, 0.3, 0.4, 0.25).map { (device.displayHeight * it).toInt() }.first { holds(x, it) }
        shot("read-92-selected")
        tap(By.text("Look up"))
        device.wait(Until.gone(By.desc("Green")), 10_000)
        shot("read-92-look-up")
        device.pressBack()
        ink()
        assertTrue(holds(x, y))
        ink()
        shot("read-93-again")
        device.click(x, y)
        tap(By.text("Remove"))
        assertTrue(device.wait(Until.gone(By.text("Remove")), 10_000))
        Thread.sleep(2_000)
        device.click(x, y)
        find(By.desc("Contents"))
        device.click(x, y)
        assertTrue(device.wait(Until.gone(By.desc("Contents")), 10_000))
        assertTrue(holds(x, y))
        ink()
        shot("read-93-highlight")
        device.click(x, y)
        find(By.text("Remove"))
        tap(By.text("Share"))
        find(By.text("Picture"))
        shot("read-93-share")
        device.pressBack()
        device.wait(Until.gone(By.text("Picture")), 10_000)
        find(By.clazz("android.widget.EditText")).text = "Ask the Gryphon"
        shot("read-94-note")
        tap(By.text("Done"))
        device.wait(Until.gone(By.text("Remove")), 10_000)
        showControls()
        if (!device.hasObject(By.desc("Remove bookmark"))) tap(By.desc("Bookmark"))
        find(By.desc("Remove bookmark"))
        tap(By.desc("Contents"))
        tap(By.desc("Clear search"))
        tap(By.text("Highlights"))
        find(By.text("Ask the Gryphon"))
        find(By.text("Mind the baby."))
        shot("read-95-highlights")
        tap(By.text("Ask the Gryphon"))
        device.wait(Until.gone(By.text("Highlights")), 10_000)
    }

    private fun count(
        all: Boolean,
        name: String,
    ) {
        tap(By.desc("Contents"))
        tap(By.text("Leave sections out"))
        listOf("CHAPTER XII.", "THE FULL PROJECT GUTENBERG").forEach { section ->
            reach(By.textStartsWith(section))
            val other = By.checked(!all).hasDescendant(By.textStartsWith(section))
            if (device.wait(Until.hasObject(other), 3_000)) tap(other)
        }
        shot(name)
        tap(By.text("Done"))
        device.pressBack()
        assertTrue(device.wait(Until.gone(By.textStartsWith("CHAPTER XII.")), 10_000))
    }

    private fun turnByItself() {
        val before = find(By.textStartsWith("Page ")).text
        tap(By.desc("Reading timer"))
        find(By.text("15 s"))
        shot("read-97-timer")
        tap(By.text("15 s"))
        find(By.text("Stop"))
        shot("read-97-turns")
        Thread.sleep(50_000)
        showControls()
        shot("read-97-turned")
        assertNotEquals(before, find(By.textStartsWith("Page ")).text)
        tap(By.text("Stop automatic page turning"))
        assertTrue(device.wait(Until.gone(By.text("Stop automatic page turning")), 10_000))
    }

    private fun ink() {
        tap(By.desc("Green"))
        assertTrue(device.wait(Until.gone(By.desc("Green")), 10_000))
        Thread.sleep(2_000)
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

    private companion object {
        const val NOTE = "Footnotes are shown without leaving the page."
    }
}
