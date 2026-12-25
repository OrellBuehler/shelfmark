package app.shelfmark.reader

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.testTimeSource
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

private class FakeEngine(
    private val scope: TestScope,
    private val pages: Int,
    private val animation: Long,
    private val dropsWhileBusy: Boolean,
    private val jams: Boolean,
    private val queues: Boolean,
    private val doubles: Boolean,
) : ReaderEngine {
    private var page = 0
    private var waiting = 0
    private var busy = false
    override val chapters = emptyList<Chapter>()
    override val place get() = Place("c${page / 10}", (page % 10) / 10.0, page / pages.toDouble())

    override fun turn(forward: Boolean) {
        if (busy && dropsWhileBusy) return
        waiting++
        if (busy && queues) return
        busy = true
        scope.launch {
            do {
                delay(animation)
                val step = if (doubles && waiting > 1) 2 else 1
                page = (page + step).coerceAtMost(pages - 1)
                waiting--
            } while (queues && waiting > 0)
            busy = false
        }
    }

    override fun goTo(place: Place) {
        if (jams) return
        page = (place.totalProgression * pages + 0.5).toInt()
    }

    override fun goTo(chapter: Chapter) = Unit

    override fun goTo(progress: Double) = Unit

    override fun apply(look: Look) = Unit
}

@OptIn(ExperimentalCoroutinesApi::class)
class PageTurnTestTest {
    private fun report(
        pages: Int = 100,
        animation: Long = 200,
        drops: Boolean = false,
        jams: Boolean = false,
        queues: Boolean = false,
        doubles: Boolean = false,
    ): PageTurnReport? {
        var found: PageTurnReport? = null
        runTest {
            val engine = FakeEngine(this, pages, animation, drops, jams, queues, doubles)
            found = PageTurnTest(engine, FrameMeter(), testTimeSource).run()
            if (!jams) assertEquals(0.0, engine.place.totalProgression)
        }
        return found
    }

    @Test
    fun everyTapIsCounted() {
        assertEquals(0, report()?.lostTaps)
        assertEquals(20, report()?.turns)
    }

    @Test
    fun tapsDroppedDuringTheAnimationAreLost() {
        assertEquals(9, report(drops = true)?.lostTaps)
    }

    @Test
    fun tapsThatWaitForTheirTurnAreNotLost() {
        assertEquals(0, report(animation = 500, queues = true)?.lostTaps)
    }

    @Test
    fun tapsThatTurnTwoPagesAreBelowZero() {
        assertEquals(-1, report(queues = true, doubles = true)?.lostTaps)
    }

    @Test
    fun lostTapsAreUnknownWhenTheBookCannotGoBack() {
        val report = report(jams = true)
        assertEquals(20, report?.turns)
        assertNull(report?.lostTaps)
    }

    @Test
    fun aShortBookIsTurnedToItsEnd() {
        assertEquals(4, report(pages = 5)?.turns)
        assertNull(report(pages = 1))
    }

    @Test
    fun framesThatComeLateAreMissed() {
        val meter = FrameMeter()
        listOf(0.0, 0.01, 0.02, 0.05, 0.06).forEach { meter.frame(it, 0.01) }
        assertEquals(4, meter.frames)
        assertEquals(2, meter.missed)
        assertEquals(30, (meter.longest * 1000 + 0.5).toInt())
    }
}
