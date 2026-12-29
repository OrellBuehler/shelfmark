package app.shelfmark.android

import android.content.Intent
import android.graphics.Rect
import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.rules.TestName
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

abstract class PhoneTest {
    protected val instrumentation = InstrumentationRegistry.getInstrumentation()
    protected val device = UiDevice.getInstance(instrumentation)
    protected val title = By.text("Alice's Adventures in Wonderland")

    @get:Rule
    val test = TestName()

    protected fun openLibrary() {
        server("online")
        start()
        if (!device.wait(Until.hasObject(By.text("Library")), 10_000)) signIn()
        tap(By.text("Library"))
        runCatching { device.wait(Until.findObject(By.desc("Clear search")), 3_000)?.click() }
        tap(By.text("All"))
        find(title)
    }

    protected fun openBook(
        title: String,
        search: String,
        read: String,
        author: String = "Nora Feld",
    ) {
        find(By.clazz("android.widget.EditText")).text = search
        device.wait(Until.gone(this.title), 10_000)
        tap(By.text(title))
        tap(By.text(read))
        assertTrue(device.wait(Until.gone(By.text(author)), 60_000))
        closeGuide()
    }

    protected fun openBook() {
        tap(title)
        tap(By.textStartsWith("Read"))
        assertTrue(device.wait(Until.gone(By.text("Lewis Carroll")), 60_000))
        closeGuide()
    }

    protected fun closeGuide() {
        if (!device.wait(Until.hasObject(By.text("Got it")), 3_000)) return
        shot("guide")
        tap(By.text("Got it"))
        assertTrue(device.wait(Until.gone(By.text("Got it")), 10_000))
    }

    protected fun start() {
        val app = instrumentation.targetContext
        val flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK
        app.startActivity(Intent(app, MainActivity::class.java).addFlags(flags))
    }

    protected fun signIn() {
        find(By.text("Sign in"))
        device.findObjects(By.clazz("android.widget.EditText")).zip(listOf(SERVER, "admin", "correct horse")).forEach { (field, text) ->
            field.text = text
        }
        shot("0-sign-in")
        tap(By.text("Sign in").enabled(true))
        find(By.textContains("authenticator app"))
        find(By.clazz("android.widget.EditText")).text = "123456"
        shot("0-sign-in-code")
        tap(By.text("Sign in").enabled(true))
    }

    protected fun server(state: String) {
        val answer =
            generateSequence {
                runCatching { (URL("$SERVER/$state").openConnection() as HttpURLConnection).responseCode }
                    .onFailure { SystemClock.sleep(1_000) }
                    .getOrDefault(0)
            }.take(60).firstOrNull { it != 0 }
        assertEquals(204, answer)
    }

    protected fun showControls() {
        repeat(10) {
            if (device.hasObject(By.desc("Contents"))) return
            device.click(device.displayWidth / 2, device.displayHeight / 2)
            if (device.wait(Until.hasObject(By.desc("Contents")), 3_000)) return
        }
        shot("no-controls")
        error("The reader never showed its controls")
    }

    protected fun find(
        what: BySelector,
        wait: Long = 30_000,
    ): UiObject2 {
        val end = SystemClock.uptimeMillis() + wait
        while (SystemClock.uptimeMillis() < end) {
            device.wait(Until.findObject(what), 1_000)?.let { return it }
            device.findObject(By.res("android:id/aerr_wait"))?.click()
        }
        shot("missing-${test.methodName}")
        error("$what did not appear")
    }

    protected fun tap(what: BySelector) {
        var before: Rect? = null
        repeat(20) {
            val found = find(what)
            val bounds = runCatching { found.visibleBounds }.getOrNull()
            if (bounds != null && bounds == before && runCatching { found.click() }.isSuccess) return
            before = bounds
            Thread.sleep(200)
        }
        find(what).click()
    }

    protected fun reach(what: BySelector) {
        val x = device.displayWidth / 2
        repeat(8) {
            val found = device.wait(Until.findObject(what), 2_000)
            if (runCatching { found?.visibleBounds?.centerY() }.getOrNull()?.let { it < device.displayHeight * 4 / 5 } == true) return
            device.swipe(x, device.displayHeight * 3 / 4, x, device.displayHeight / 4, 20)
        }
        find(what)
    }

    protected fun shot(name: String) {
        Thread.sleep(1_000)
        val folder = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir") ?: return
        File(folder).mkdirs()
        device.takeScreenshot(File(folder, "$name.png"))
    }

    private companion object {
        const val SERVER = "http://10.0.2.2:8765"
    }
}
