package app.shelfmark.android

import android.content.Intent
import android.os.SystemClock
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ReaderTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @Test
    fun readiumTurnsPages() = readWith("Readium")

    @Test
    fun rustTurnsPages() = readWith("Rust")

    private fun readWith(engine: String) {
        val app = instrumentation.targetContext
        val start = Intent(app, MainActivity::class.java)
        app.startActivity(start.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
        val book = find(By.text("Alice's Adventures in Wonderland"))
        shot("$engine-1-shelf")
        book.click()
        choose(engine)
        if (engine == "Readium") find(By.clazz("android.webkit.WebView"))
        showControls()
        shot("$engine-2-controls")
        find(By.desc("Look")).click()
        find(By.text("Sepia")).click()
        shot("$engine-3-look")
        device.pressBack()
        find(By.desc("Test page turns")).click()
        Thread.sleep(40_000)
        find(By.text("Pages turned"), 120_000)
        shot("$engine-4-report")
        val report = device.findObjects(By.textContains("")).map { it.text }
        Log.i("ReaderTest", "$engine $report")
        assertTrue("$report", "20" in report)
        find(By.text("Close")).click()
        find(By.desc("Contents")).click()
        find(By.textStartsWith("CHAPTER II.")).click()
        device.wait(Until.gone(By.textStartsWith("CHAPTER III.")), 10_000)
        shot("$engine-5-chapter")
        showControls()
        find(By.desc("Back to books")).click()
        find(By.text("Add book"))
        shot("$engine-6-progress")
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
}
