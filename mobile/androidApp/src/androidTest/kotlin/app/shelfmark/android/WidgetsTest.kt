package app.shelfmark.android

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import org.junit.Assert.assertTrue
import org.junit.Test

class WidgetsTest : PhoneTest() {
    @Test
    fun widgetsShowTheBookAndLeadBackToIt() {
        openLibrary()
        pin(BookWidgetReceiver::class.java)
        pin(TodayWidgetReceiver::class.java)
        openBook()
        val middle = device.displayHeight / 2
        repeat(3) {
            device.swipe(device.displayWidth * 4 / 5, middle, device.displayWidth / 5, middle, 20)
            Thread.sleep(6_000)
        }
        device.pressHome()
        find(title)
        find(By.text("3 days in a row"))
        shot("widgets")

        start()
        find(By.text("Library"))
        device.pressHome()
        tap(title)
        assertTrue(device.wait(Until.gone(By.text("3 days in a row")), 30_000))
        closeGuide()
        showControls()
        shot("widgets-book")
        device.pressHome()
        tap(By.text("3 days in a row"))
        find(By.text("Edit goals"))
        shot("widgets-insights")
    }

    private fun pin(widget: Class<*>) {
        val app = instrumentation.targetContext
        assertTrue(AppWidgetManager.getInstance(app).requestPinAppWidget(ComponentName(app, widget), null, null))
        find(By.pkg("com.google.android.apps.nexuslauncher"))
        shot("widgets-pin-${widget.simpleName}")
        tap(By.pkg("com.google.android.apps.nexuslauncher").textStartsWith("Add").clickable(true))
        find(By.text("Library"))
    }
}
