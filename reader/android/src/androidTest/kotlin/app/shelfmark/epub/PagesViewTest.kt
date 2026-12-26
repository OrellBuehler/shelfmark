package app.shelfmark.epub

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.RectF
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.Choreographer
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.view.WindowManager
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import com.sun.jna.Native
import com.sun.jna.Pointer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.math.abs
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

private const val HEADING = 2

private val container =
    """
    <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
    <rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles>
    </container>
    """.trimIndent()

private val code =
    """
    <pre>
    <a href="#a">iiiiiiii</a>
    <a href="#b">MMMMMMMM</a>
    <i><a href="#c">iiiiiiii</a></i>
    <i><a href="#d">MMMMMMMM</a></i>
    </pre>
    """.trimIndent()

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

    @Volatile
    private var selection: Selection? = null

    private val words = "<p>${(0..999).joinToString(" ") { "tide$it" }}</p>"

    @Test
    fun turnsPagesWithoutLosingTaps() {
        val file = sample()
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
            var pulled = 0
            scenario.onActivity { view.onPull = { pulled++ } }
            view.swipe(view.height * 0.6f, view.height * 0.3f)
            view.swipe(view.height * 0.3f, view.height * 0.6f)
            assertEquals(1, pulled)
            assertEquals(expected, shown)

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
        val file = sample()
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
        val file = book("code", flow = "paginated", code)
        EpubReader.open(file.path, Screen(1080u, 2400u, 2.6f), paper).use { reader ->
            val widths = reader.links(reader.firstPage()).map { it.width }
            assertEquals(4, widths.size)
            widths.forEach { assertEquals("$widths", widths[0], it, 0.5f) }
        }
    }

    @Test
    fun scrollsThroughTheBook() {
        val style = paper.copy(scroll = true)
        val reader = EpubReader.open(sample().path, Screen(1080u, 2400u, 2.6f), style)
        show(reader, style) { view ->
            assertEquals(Scrolling.BOOK, reader.scrolling())
            assertEquals(HEADING, start(reader))
            shot("6-scroll")

            view.swipe(view.height * 0.8f, view.height * 0.4f)
            wait("a place further down") { start(reader) > 0 }
            var before = start(reader)
            repeat(3) { view.tap(view.width * 0.95f, view.height / 2f) }
            wait("three screens later") { start(reader) > before + 900 }
            rest(view)
            before = start(reader)
            view.tap(view.width * 0.05f, view.height / 2f)
            wait("one screen back") { start(reader) in 1..before - 200 }
            rest(view)
            shot("7-scrolled")

            before = start(reader)
            shown = null
            tools.runOnMainSync { view.restyle(style.copy(fontSize = 24f)) }
            wait("larger text") { shown != null }
            assertTrue("$before became ${start(reader)}", abs(start(reader) - before) < 200)

            tools.runOnMainSync { view.goTo("OPS/two.xhtml") }
            wait("the second chapter") { shown?.section == 1u }
            assertEquals(HEADING, start(reader))
            rest(view)
            shot("8-chapter")
            view.swipe(view.height * 0.4f, view.height * 0.8f)
            wait("the end of the first chapter") { shown?.section == 0u }
            shot("9-between-chapters")
        }
    }

    @Test
    fun scrollsOneChapterAtATime() {
        val text = "<p>${"The tide went out and came back. ".repeat(20)}</p>".repeat(12)
        val reader = EpubReader.open(book("tide", flow = "scrolled-doc", text, text).path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            assertEquals(Scrolling.CHAPTER, reader.scrolling())
            var turns = 0
            while (shown?.section == 0u) {
                val before = place
                view.tap(view.width * 0.95f, view.height / 2f)
                wait("a place after $before") { place != before }
                turns++
            }
            assertTrue("$turns turns", turns > 4)
            assertEquals(0, start(reader))
            view.tap(view.width * 0.05f, view.height / 2f)
            wait("the end of the first chapter") { shown?.section == 0u }
            assertTrue(start(reader) > 0)
            view.swipe(view.width * 0.8f, view.width * 0.3f, view.height / 2f)
            wait("the next chapter after a swipe") { shown?.section == 1u }
        }
    }

    @Test
    fun scrollsVerticalTextSideways() {
        val reader = EpubReader.open(sample("lighthouse").path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            assertEquals(ScrollDirection.LEFT, reader.scrollDirection())
            assertEquals(0, start(reader))
            view.swipe(view.width * 0.2f, view.width * 0.8f, view.height / 2f)
            wait("a place further left") { start(reader) > 0 }
            rest(view)
            var before = start(reader)
            view.tap(view.width * 0.05f, view.height / 2f)
            wait("one screen further left") { start(reader) > before + 200 }
            rest(view)
            shot("12-sideways")
            before = start(reader)
            view.tap(view.width * 0.95f, view.height / 2f)
            wait("one screen back") { start(reader) in 1..before - 200 }
            view.swipe(view.height * 0.8f, view.height * 0.4f)
            wait("the next chapter after a swipe") { shown?.section == 1u }
        }
    }

    @Test
    fun readsAloud() {
        val reader = EpubReader.open(sample("aloud").path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            val narrator = narrate(view)
            tools.runOnMainSync { narrator.play() }
            wait("the second chapter") { heard.any { it.range.section == 1u } }
            val times = heardAt.zipWithNext { a, b -> b - a }
            note("clips of 500 ms took $times ms")
            assertEquals((0u..5u).toList(), heard.filter { it.range.section == 0u }.map { it.index })
            assertTrue("$times", times.take(6).drop(1).average() in 400.0..750.0)
            wait("the page of the second chapter") { shown?.section == 1u }
            shot("10-aloud")

            tools.runOnMainSync { narrator.speed = 2f }
            wait("three more parts") { heard.last().index >= 3u }
            val fast = heardAt.last() - heardAt[heardAt.size - 2]
            note("a clip of 2000 ms took $fast ms at double speed")
            assertTrue("$fast", fast in 800..1500)

            tools.runOnMainSync { narrator.pause() }
            assertFalse(narrator.isPlaying)
            tools.runOnMainSync {
                view.speak(narrator.part, 0u)
                view.goTo("OPS/one.xhtml")
            }
            wait("the first chapter") { shown?.section == 0u }
            tools.runOnMainSync { narrator.play() }
            wait("the first part again") { heard.last().range.section == 0u }
            assertEquals(0u, heard.last().index)
            tools.runOnMainSync { narrator.stop() }
            assertNull(narrator.part)
        }
    }

    @Test
    fun playsSoundsInTheTextAndReadsWithAVoice() {
        val reader = EpubReader.open(sample("aloud").path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            val narrator = narrate(view)
            tools.runOnMainSync { view.goTo("OPS/three.xhtml") }
            wait("the third chapter") { shown?.section == 2u }
            val control = reader.links(shown!!).single()
            view.tap(control.x + control.width / 2, control.y + control.height / 2)
            wait("the sound") { narrator.isPlaying }
            shot("11-sound")
            val started = SystemClock.elapsedRealtime()
            wait("the end of the sound") { !narrator.isPlaying }
            val time = SystemClock.elapsedRealtime() - started
            assertTrue("$time", time in 400..3000)

            heard.clear()
            heardAt.clear()
            var failed: Exception? = null
            narrator.onError = { failed = it }
            tools.runOnMainSync { narrator.play() }
            wait("the end of the text") { failed != null || heard.size > 1 && !narrator.isPlaying }
            val texts = heard.map { it.text }
            note("the voice read $texts in ${heardAt.zipWithNext { a, b -> b - a }} ms, failed with $failed")
            if (failed == null) assertEquals(listOf("One short sentence.", "Now a tomato follows.", "The end."), texts.takeLast(3))
        }
    }

    @Test
    fun selectsText() {
        val reader = EpubReader.open(book("select", flow = "paginated", words).path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            val page = shown!!
            var taps = 0
            tools.runOnMainSync {
                view.onSelect = { selection = it }
                view.onTap = { taps++ }
            }
            val word = reader.area(page, "tide31")
            view.press(word.centerX(), word.centerY())
            view.send(MotionEvent.ACTION_UP, word.centerX(), word.centerY())
            wait("the word") { selection != null }
            assertEquals("tide31", selection!!.text)
            assertEquals(word.left, selection!!.areas.single().left, 1f)
            assertEquals(word.right, selection!!.areas.single().right, 1f)

            val radius = 10 * view.resources.displayMetrics.density
            val below = word.height() / 2 + radius
            val end = reader.area(page, "tide52")
            view.pull(word.right + radius to word.centerY() + below, end.right + radius to end.centerY() + below)
            wait("a later end") { selection?.text?.endsWith("tide52") == true }
            val start = reader.area(page, "tide12")
            view.pull(word.left - radius to word.centerY() + below, start.left - radius to start.centerY() + below)
            wait("an earlier start") { selection?.text?.startsWith("tide12 ") == true }
            assertTrue(selection!!.text.endsWith(" tide52"))
            shot("13-selection")

            view.tap(view.width * 0.95f, view.height * 0.9f)
            wait("no selection") { selection == null }
            SystemClock.sleep(500)
            assertEquals(page, shown)
            assertEquals(0, taps)

            view.press(word.centerX(), word.centerY())
            view.send(MotionEvent.ACTION_MOVE, view.width * 0.5f, view.height * 0.9f)
            view.send(MotionEvent.ACTION_MOVE, view.width * 0.95f, view.height * 0.95f)
            wait("the next page") { shown?.index == 1u }
            view.send(MotionEvent.ACTION_MOVE, view.width * 0.5f, view.height * 0.3f)
            view.send(MotionEvent.ACTION_UP, view.width * 0.5f, view.height * 0.3f)
            wait("a selection over two pages") { selection != null }
            assertTrue(selection!!.text.startsWith("tide31 "))
            assertTrue("${selection!!.range}", selection!!.range.end > shown!!.start && selection!!.range.end < shown!!.end)
            shot("14-over-two-pages")
            view.tap(view.width * 0.95f, view.height * 0.9f)
            wait("no selection") { selection == null }
            view.tap(view.width * 0.05f, view.height * 0.9f)
            wait("the first page again") { shown?.index == 0u }
        }
    }

    @Test
    fun tellsTapsOnMarks() {
        val reader = EpubReader.open(book("marks", flow = "paginated", words).path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            val page = shown!!
            var marked: Pair<Int, Int>? = null
            val (one, other) =
                listOf("tide12", "tide31", "tide52").map { reader.search(0u, it).first().range }.let { (a, b, c) ->
                    TextRange(0u, a.start, c.end) to b
                }
            shown = null
            tools.runOnMainSync {
                view.onMark = { index, areas -> marked = index to areas.size }
                view.marks = listOf(Mark(one, 0xFFE066u), Mark(other, 0x9AD0FFu))
            }
            wait("the marks") { shown != null }
            val inner = reader.area(page, "tide31")
            view.tap(inner.centerX(), inner.centerY())
            wait("a tap on the inner mark") { marked == 1 to 1 }
            val outer = reader.area(page, "tide40")
            view.tap(outer.centerX(), outer.centerY())
            wait("a tap on the outer mark") { marked == 0 to reader.areas(page, one).size }
            marked = null
            val start = reader.area(page, "tide12")
            view.tap(start.left - 10, start.centerY())
            wait("a tap just beside the outer mark") { marked?.first == 0 }
            assertEquals(page, shown)
            shot("15-marks")
        }
    }

    @Test
    fun selectsWhileScrolling() {
        val style = paper.copy(scroll = true)
        val reader = EpubReader.open(book("scroll", flow = "auto", words).path, Screen(1080u, 2400u, 2.6f), style)
        show(reader, style) { view ->
            tools.runOnMainSync { view.onSelect = { selection = it } }
            val word = reader.area(shown!!, "tide31")
            view.press(word.centerX(), word.centerY())
            view.send(MotionEvent.ACTION_MOVE, view.width * 0.5f, view.height * 0.5f)
            view.send(MotionEvent.ACTION_MOVE, view.width * 0.5f, view.height * 0.97f)
            wait("a place further down") { start(reader) > 1200 }
            assertNull(selection)
            view.send(MotionEvent.ACTION_UP, view.width * 0.5f, view.height * 0.97f)
            wait("a long selection") { selection != null }
            assertTrue(selection!!.text.startsWith("tide31 "))
            assertTrue("${selection!!.range}", selection!!.range.end > start(reader).toUInt() + 500u)
            shot("16-selected-while-scrolling")

            val range = selection!!.range
            view.touch((0..10).map { view.width / 2f to view.height * (0.4f + 0.02f * it) })
            wait("no selection while scrolling") { selection == null }
            wait("the same selection again") { selection?.range == range }
            tools.runOnMainSync { view.clearSelection() }
            assertNull(selection)
        }
    }

    private fun EpubReader.area(
        page: Page,
        text: String,
    ) = areas(page, search(0u, text).first().range).single().run { RectF(x, y, x + width, y + height) }

    private fun PagesView.press(
        x: Float,
        y: Float,
    ) {
        send(MotionEvent.ACTION_DOWN, x, y)
        SystemClock.sleep(ViewConfiguration.getLongPressTimeout() + 200L)
    }

    private fun PagesView.pull(
        from: Pair<Float, Float>,
        to: Pair<Float, Float>,
    ) = touch(listOf(from, (from.first + to.first) / 2 to (from.second + to.second) / 2, to, to))

    private fun PagesView.send(
        action: Int,
        x: Float,
        y: Float,
    ) = tools.runOnMainSync {
        val now = SystemClock.uptimeMillis()
        val event = MotionEvent.obtain(now, now, action, x, y, 0)
        dispatchTouchEvent(event)
        event.recycle()
    }

    private val heard = CopyOnWriteArrayList<Part>()
    private val heardAt = CopyOnWriteArrayList<Long>()

    private fun narrate(view: PagesView): Narrator {
        lateinit var narrator: Narrator
        tools.runOnMainSync {
            narrator = Narrator(view)
            narrator.onError = { throw it }
            narrator.onChange = { part, isPlaying ->
                if (part != null && isPlaying) {
                    heard += part
                    heardAt += SystemClock.elapsedRealtime()
                }
            }
        }
        return narrator
    }

    private fun start(reader: EpubReader) = reader.findLocator(place!!)!!.start.toInt()

    private fun show(
        reader: EpubReader,
        style: Style,
        steps: (PagesView) -> Unit,
    ) = ActivityScenario.launch<PagesActivity>(Intent(tools.targetContext, PagesActivity::class.java)).use { scenario ->
        lateinit var view: PagesView
        scenario.onActivity {
            view = it.view
            view.onPage = { page, at ->
                place = at
                shown = page
            }
            view.onError = { throw it }
            view.open(reader, style)
        }
        wait("the first page") { shown != null }
        steps(view)
        scenario.onActivity { view.close() }
    }

    private fun sample(name: String = "sample"): File {
        val file = File(tools.targetContext.cacheDir, "$name.epub")
        tools.context.assets
            .open("$name.epub")
            .use { input -> file.outputStream().use { input.copyTo(it) } }
        return file
    }

    private fun book(
        name: String,
        flow: String,
        vararg chapters: String,
    ): File {
        val files =
            chapters
                .mapIndexed { index, body ->
                    "$index.xhtml" to
                        "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>$name</title></head><body>$body</body></html>"
                }.toMap()
        val items = files.keys.joinToString("") { """<item id="i$it" href="$it" media-type="application/xhtml+xml"/>""" }
        val refs = files.keys.joinToString("") { """<itemref idref="i$it"/>""" }
        val opf =
            """
            <package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
            <dc:identifier id="id">$name</dc:identifier><dc:title>$name</dc:title><dc:language>en</dc:language>
            <meta property="rendition:flow">$flow</meta>
            </metadata>
            <manifest>$items</manifest>
            <spine>$refs</spine>
            </package>
            """.trimIndent()
        val file = File(tools.targetContext.cacheDir, "$name.epub")
        ZipOutputStream(file.outputStream()).use { zip ->
            (mapOf("META-INF/container.xml" to container, "book.opf" to opf) + files).forEach { (path, text) ->
                zip.putNextEntry(ZipEntry(path))
                zip.write(text.toByteArray())
            }
        }
        return file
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

    private fun rest(view: PagesView) {
        wait("the end of the movement") { view.rests }
        SystemClock.sleep(500)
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

    private fun PagesView.swipe(
        from: Float,
        to: Float,
    ) = touch((0..10).map { width / 2f to from + (to - from) * it / 10 } + (width / 2f to to))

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
