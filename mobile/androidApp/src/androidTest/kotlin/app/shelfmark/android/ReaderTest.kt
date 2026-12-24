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
    fun aBookOpensAndTurnsItsPages() {
        val app = instrumentation.targetContext
        app.startActivity(Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        val book = find(By.text("Alice's Adventures in Wonderland"))
        shot("1-shelf")
        book.click()
        find(By.clazz("android.webkit.WebView"))
        showControls()
        shot("2-controls")
        find(By.desc("Look")).click()
        find(By.text("Sepia")).click()
        shot("3-look")
        device.pressBack()
        find(By.desc("Test page turns")).click()
        Thread.sleep(40_000)
        find(By.text("Pages turned"), 120_000)
        shot("4-report")
        val report = device.findObjects(By.textContains("")).map { it.text }
        Log.i("ReaderTest", "$report")
        assertTrue("$report", "20" in report)
        find(By.text("Close")).click()
        find(By.desc("Contents")).click()
        find(By.textStartsWith("CHAPTER II.")).click()
        device.wait(Until.gone(By.textStartsWith("CHAPTER III.")), 10_000)
        shot("5-chapter")
        showControls()
        find(By.desc("Back to books")).click()
        find(By.text("Add book"))
        shot("6-progress")
    }

    private fun showControls() {
        repeat(10) {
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
