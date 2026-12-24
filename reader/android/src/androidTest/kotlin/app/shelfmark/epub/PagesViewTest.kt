package app.shelfmark.epub

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.Choreographer
import android.view.MotionEvent
import android.view.WindowManager
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import com.sun.jna.Native
import com.sun.jna.Pointer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.math.roundToInt

private val paper =
    Style(
        fontSize = 18f,
        marginTop = 48f,
        marginRight = 24f,
        marginBottom = 40f,
        marginLeft = 24f,
        background = 0xFCFEFDu,
        ink = 0x111E18u,
        link = 0x1F5FBFu,
    )

private val code =
    listOf(
        "META-INF/container.xml" to
            """
            <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
            <rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles>
            </container>
            """.trimIndent(),
        "book.opf" to
            """
            <package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
            <dc:identifier id="id">code</dc:identifier><dc:title>Code</dc:title><dc:language>en</dc:language>
            </metadata>
            <manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest>
            <spine><itemref idref="a"/></spine>
            </package>
            """.trimIndent(),
        "a.xhtml" to
            """
            <html xmlns="http://www.w3.org/1999/xhtml"><head><title>Code</title></head><body><pre>
            <a href="#a">iiiiiiii</a>
            <a href="#b">MMMMMMMM</a>
            <i><a href="#c">iiiiiiii</a></i>
            <i><a href="#d">MMMMMMMM</a></i>
            </pre></body></html>
            """.trimIndent(),
    )

class PagesActivity : Activity() {
    lateinit var view: PagesView

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        view = PagesView(this)
        setContentView(view)
    }
}

class PagesViewTest {
    private val tools = InstrumentationRegistry.getInstrumentation()
    private val output = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")

    @Volatile
    private var shown: Page? = null

    @Volatile
    private var place: Locator? = null

    @Volatile
    private var hit: Hit? = null

    @Test
    fun turnsPagesWithoutLosingTaps() {
        val file = File(tools.targetContext.cacheDir, "sample.epub")
        tools.context.assets
            .open("sample.epub")
            .use { input -> file.outputStream().use { input.copyTo(it) } }
        val reader = EpubReader.open(file.path, Screen(1080u, 2400u, 2.6f), paper)
        assertEquals("The Light Behind the Breakwater", reader.info().title)
        assertEquals(listOf("The Light", "Later that day", "The Notebook"), reader.contents().map { it.title })

        ActivityScenario.launch<PagesActivity>(Intent(tools.targetContext, PagesActivity::class.java)).use { scenario ->
            lateinit var view: PagesView
            var started = 0L
            scenario.onActivity {
                view = it.view
                view.onPage = { page, at ->
                    if (shown == null) note("first page after ${SystemClock.elapsedRealtime() - started} ms")
                    shown = page
                    place = at
                }
                view.onHit = { hit = it }
                view.onError = { throw it }
                started = SystemClock.elapsedRealtime()
                view.open(reader, paper)
            }
            wait("the first page") { shown != null }
            wait("the paper on the screen") { tools.uiAutomation.takeScreenshot()?.getPixel(8, view.height / 2) == 0xFFFCFEFD.toInt() }
            shot("1-first")

            val first = reader.firstPage()
            val link = reader.links(first).first()
            view.tap(link.x + link.width / 2, link.y + link.height / 2)
            wait("the footnote") { hit != null }
            assertEquals("a tap at $link got $hit", "Footnotes are shown without leaving the page.", (hit as? Hit.Note)?.text)

            val frames = mutableListOf<Long>()
            var counting = true
            scenario.onActivity {
                val clock = Choreographer.getInstance()
                clock.postFrameCallback(
                    object : Choreographer.FrameCallback {
                        override fun doFrame(at: Long) {
                            frames += at
                            if (counting) clock.postFrameCallback(this)
                        }
                    },
                )
            }
            var expected = first
            repeat(10) {
                view.tap(view.width * 0.95f, view.height / 2f)
                expected = reader.nextPage(expected)!!
            }
            wait("ten pages later") { shown == expected }
            scenario.onActivity { counting = false }
            val gaps = frames.zipWithNext { a, b -> (b - a) / 1e6 }
            note("${frames.size} frames during ten quick turns, longest gap ${gaps.max().roundToInt()} ms")
            SystemClock.sleep(600)
            shot("2-later")

            view.swipe(view.width * 0.3f, view.width * 0.8f, view.height / 2f)
            expected = reader.previousPage(expected)!!
            wait("one page back") { shown == expected }
            repeat(2) {
                view.swipe(view.width * 0.8f, view.width * 0.3f, view.height / 2f)
                expected = reader.nextPage(expected)!!
            }
            wait("two pages forward") { shown == expected }

            val kept = place!!
            shown = null
            scenario.onActivity {
                view.restyle(
                    paper.copy(background = 0x111916u, ink = 0xEBF2EFu, link = 0x8AB4F8u, bookColors = false, fontSize = 24f),
                )
            }
            wait("the new look") { shown != null }
            val start = reader.findLocator(kept)!!.start
            assertTrue(shown!!.start <= start && start < shown!!.end)
            shot("3-dark")

            scenario.onActivity { view.goTo("OPS/two.xhtml") }
            wait("the second chapter") { shown?.section == 1u }
            shot("4-chapter")

            val word = reader.search(1u, "Japanese").first().range
            assertNotNull(reader.locator(word).cfi)
            scenario.onActivity { view.marks = listOf(Mark(word, 0xFFE066u)) }
            SystemClock.sleep(600)
            shot("5-mark")
        }
        reader.close()
    }

    @Test
    fun drawsPagesQuickly() {
        val file = File(tools.targetContext.cacheDir, "sample.epub")
        tools.context.assets
            .open("sample.epub")
            .use { input -> file.outputStream().use { input.copyTo(it) } }
        EpubReader.open(file.path, Screen(1080u, 2400u, 2.6f), paper).use { reader ->
            var page: Page? = reader.firstPage()
            assertFalse(reader.render(page!!, emptyList()).isEmpty())
            val pixels = ByteBuffer.allocateDirect(1080 * 2400 * 4)
            val address = Pointer.nativeValue(Native.getDirectBufferPointer(pixels)).toULong()
            val times = mutableListOf<Long>()
            while (page != null) {
                val started = SystemClock.elapsedRealtimeNanos()
                reader.renderInto(page, emptyList(), address, pixels.capacity().toULong())
                times += (SystemClock.elapsedRealtimeNanos() - started) / 1_000_000
                page = reader.nextPage(page)
            }
            note("${times.size} pages drawn in ${times.average().roundToInt()} ms each, slowest ${times.max()} ms")
        }
    }

    @Test
    fun codeUsesAFixedWidthFont() {
        val file = File(tools.targetContext.cacheDir, "code.epub")
        ZipOutputStream(file.outputStream()).use { zip ->
            code.forEach { (name, text) ->
                zip.putNextEntry(ZipEntry(name))
                zip.write(text.toByteArray())
            }
        }
        EpubReader.open(file.path, Screen(1080u, 2400u, 2.6f), paper).use { reader ->
            val widths = reader.links(reader.firstPage()).map { it.width }
            assertEquals(4, widths.size)
            widths.forEach { assertEquals("$widths", widths[0], it, 0.5f) }
        }
    }

    private fun wait(
        what: String,
        done: () -> Boolean,
    ) {
        val end = SystemClock.elapsedRealtime() + 30_000
        while (!done()) {
            if (SystemClock.elapsedRealtime() > end) {
                shot("missing")
                error("still waiting for $what, at $shown")
            }
            SystemClock.sleep(10)
        }
    }

    private fun PagesView.touch(points: List<Pair<Float, Float>>) =
        tools.runOnMainSync {
            val down = SystemClock.uptimeMillis()
            points.forEachIndexed { step, (x, y) ->
                val action =
                    when (step) {
                        0 -> MotionEvent.ACTION_DOWN
                        points.lastIndex -> MotionEvent.ACTION_UP
                        else -> MotionEvent.ACTION_MOVE
                    }
                val event = MotionEvent.obtain(down, down + step * 16, action, x, y, 0)
                dispatchTouchEvent(event)
                event.recycle()
            }
        }

    private fun PagesView.tap(
        x: Float,
        y: Float,
    ) = touch(listOf(x to y, x to y))

    private fun PagesView.swipe(
        from: Float,
        to: Float,
        y: Float,
    ) = touch((0..10).map { from + (to - from) * it / 10 to y } + (to to y))

    private fun note(text: String) {
        Log.i("PagesViewTest", text)
        output?.let { File(it).mkdirs() }
        output?.let { File(it, "notes.txt").appendText("$text\n") }
    }

    private fun shot(name: String) {
        SystemClock.sleep(300)
        val image = tools.uiAutomation.takeScreenshot()
        val folder = output ?: return
        File(folder).mkdirs()
        File(folder, "$name.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
}
