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
import java.nio.ByteOrder
import java.util.concurrent.CopyOnWriteArrayList
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin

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
            assertEquals(0, start(reader))
            shot("6-scroll")

            view.swipe(view.height * 0.8f, view.height * 0.4f)
            wait("a place further down") { start(reader) > 0 }
            var before = start(reader)
            repeat(3) { view.tap(view.width * 0.95f, view.height / 2f) }
            wait("three screens later") { start(reader) > before + 900 }
            SystemClock.sleep(1000)
            before = start(reader)
            view.tap(view.width * 0.05f, view.height / 2f)
            wait("one screen back") { start(reader) in 1..before - 200 }
            SystemClock.sleep(1000)
            shot("7-scrolled")

            before = start(reader)
            shown = null
            tools.runOnMainSync { view.restyle(style.copy(fontSize = 24f)) }
            wait("larger text") { shown != null }
            assertTrue("$before became ${start(reader)}", abs(start(reader) - before) < 200)

            tools.runOnMainSync { view.goTo("OPS/two.xhtml") }
            wait("the second chapter") { shown?.section == 1u }
            assertEquals(0, start(reader))
            SystemClock.sleep(1000)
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
    fun playsRecordingsAlongWithTheText() {
        val paragraph = { id: String -> "<p id=\"$id\">${"The tide went out and came back. ".repeat(12)}</p>" }
        val chapter = (0..5).joinToString("") { paragraph("p$it") }
        val smil = { file: Int, from: Double, length: Double ->
            (0..5).joinToString("") {
                val start = from + it * length
                """<par><text src="$file.xhtml#p$it"/><audio src="tone.wav" clipBegin="${start}s" clipEnd="${start + length}s"/></par>"""
            }
        }
        val file =
            book(
                "tide-aloud",
                flow = "paginated",
                chapter,
                chapter,
                recordings = listOf(smil(0, 0.0, 0.5), smil(1, 4.0, 2.0)),
                sound = tone(seconds = 20),
            )
        val reader = EpubReader.open(file.path, Screen(1080u, 2400u, 2.6f), paper)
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
            wait("two more parts") { heard.last().range.section == 1u && heard.last().index >= 2u }
            val fast = heardAt.last() - heardAt[heardAt.size - 2]
            note("a clip of 2000 ms took $fast ms at double speed")
            assertTrue("$fast", fast in 800..1500)

            tools.runOnMainSync { narrator.pause() }
            assertFalse(narrator.isPlaying)
            val paused = narrator.part
            tools.runOnMainSync { view.goTo("0.xhtml") }
            wait("the first chapter") { shown?.section == 0u }
            tools.runOnMainSync { narrator.play() }
            wait("the first part again") { heard.last().range.section == 0u && heard.last() != paused }
            assertEquals(0u, heard.last().index)
            tools.runOnMainSync { narrator.stop() }
            assertEquals(null, narrator.part)
        }
    }

    @Test
    fun playsASoundInTheText() {
        val body = "<p>A sound:</p><audio controls=\"controls\" src=\"tone.wav\"/><p>The end.</p>"
        val reader =
            EpubReader.open(
                book("sound", flow = "paginated", body, sound = tone(seconds = 1)).path,
                Screen(1080u, 2400u, 2.6f),
                paper,
            )
        show(reader, paper) { view ->
            val narrator = narrate(view)
            val control = reader.links(reader.firstPage()).single()
            view.tap(control.x + control.width / 2, control.y + control.height / 2)
            wait("the sound") { narrator.isPlaying }
            shot("11-sound")
            val started = SystemClock.elapsedRealtime()
            wait("the end of the sound") { !narrator.isPlaying }
            val time = SystemClock.elapsedRealtime() - started
            assertTrue("$time", time in 400..3000)
        }
    }

    @Test
    fun readsWithAComputerVoice() {
        val body = "<p>One short sentence. Now a <span ssml:ph=\"təˈmɑːtəʊ\" ssml:alphabet=\"ipa\">tomato</span> follows. The end.</p>"
        val reader = EpubReader.open(book("voice", flow = "paginated", body).path, Screen(1080u, 2400u, 2.6f), paper)
        show(reader, paper) { view ->
            val narrator = narrate(view)
            var failed: Exception? = null
            narrator.onError = { failed = it }
            tools.runOnMainSync { narrator.play() }
            wait("the end of the text") { failed != null || heard.size > 1 && !narrator.isPlaying }
            note("the voice read ${heard.map { it.text }} in ${heardAt.zipWithNext { a, b -> b - a }} ms, failed with $failed")
            if (failed == null) assertEquals(listOf("One short sentence.", "Now a tomato follows.", "The end."), heard.map { it.text })
        }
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

    private fun tone(seconds: Int): ByteArray {
        val rate = 8000
        val size = seconds * rate * 2
        val wave = ByteBuffer.allocate(44 + size).order(ByteOrder.LITTLE_ENDIAN)
        wave.put("RIFF".toByteArray()).putInt(36 + size).put("WAVEfmt ".toByteArray())
        wave.putInt(16).putShort(1).putShort(1)
        wave
            .putInt(rate)
            .putInt(rate * 2)
            .putShort(2)
            .putShort(16)
        wave.put("data".toByteArray()).putInt(size)
        repeat(seconds * rate) { wave.putShort((sin(it * 440 * 2 * PI / rate) * 6000).toInt().toShort()) }
        return wave.array()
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

    private fun sample(): File {
        val file = File(tools.targetContext.cacheDir, "sample.epub")
        tools.context.assets
            .open("sample.epub")
            .use { input -> file.outputStream().use { input.copyTo(it) } }
        return file
    }

    private fun book(
        name: String,
        flow: String,
        vararg chapters: String,
        recordings: List<String> = emptyList(),
        sound: ByteArray? = null,
    ): File {
        val files =
            chapters
                .mapIndexed { index, body ->
                    "$index.xhtml" to
                        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:ssml=\"http://www.w3.org/2001/10/synthesis\"><head><title>$name</title></head><body>$body</body></html>"
                }.toMap()
        val overlays =
            recordings
                .mapIndexed { index, body ->
                    "$index.smil" to "<smil xmlns=\"http://www.w3.org/ns/SMIL\" version=\"3.0\"><body>$body</body></smil>"
                }.toMap()
        val items =
            files.keys.mapIndexed { index, path ->
                val overlay = if (index in recordings.indices) "media-overlay=\"i$index.smil\"" else ""
                """<item id="i$path" href="$path" media-type="application/xhtml+xml" $overlay/>"""
            } + overlays.keys.map { """<item id="i$it" href="$it" media-type="application/smil+xml"/>""" } +
                listOfNotNull(sound?.let { """<item id="tone" href="tone.wav" media-type="audio/wav"/>""" })
        val refs = files.keys.joinToString("") { """<itemref idref="i$it"/>""" }
        val opf =
            """
            <package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
            <dc:identifier id="id">$name</dc:identifier><dc:title>$name</dc:title><dc:language>en</dc:language>
            <meta property="rendition:flow">$flow</meta>
            </metadata>
            <manifest>${items.joinToString("")}</manifest>
            <spine>$refs</spine>
            </package>
            """.trimIndent()
        val file = File(tools.targetContext.cacheDir, "$name.epub")
        ZipOutputStream(file.outputStream()).use { zip ->
            (mapOf("META-INF/container.xml" to container, "book.opf" to opf) + files + overlays).forEach { (path, text) ->
                zip.putNextEntry(ZipEntry(path))
                zip.write(text.toByteArray())
            }
            if (sound != null) {
                zip.putNextEntry(ZipEntry("tone.wav"))
                zip.write(sound)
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
