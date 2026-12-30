@file:OptIn(ExperimentalCoroutinesApi::class)

package app.shelfmark.library

import app.shelfmark.library.db.Listening
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull

private const val MINUTE = 60_000L
private const val START = 1_800_000_000_000

private class FakeSpeaker(
    private val scope: TestScope,
) : Speaker {
    lateinit var player: Player
    private var sound: Sound? = null
    private var speed = 1f
    private var since: Long? = null
    private var before = 0L
    override var track = 0
    override val offset get() = before + ((since?.let { scope.currentTime - it } ?: 0) * speed).toLong()

    override fun load(
        sound: Sound,
        track: Int,
        offset: Long,
        speed: Float,
    ) {
        this.sound = sound
        this.speed = speed
        seek(track, offset)
    }

    override fun play() {
        since = scope.currentTime
        player.changed(plays = true, loads = false)
    }

    override fun pause() {
        before = offset
        since = null
        player.changed(plays = false, loads = false)
    }

    override fun seek(
        track: Int,
        offset: Long,
    ) {
        this.track = track
        before = offset
        if (since != null) since = scope.currentTime
    }

    override fun setSpeed(speed: Float) {
        seek(track, offset)
        this.speed = speed
    }

    override fun stop() {
        since = null
        sound = null
    }
}

private class Room(
    test: TestScope,
    private val book: Audiobook,
) : Recorder {
    val heard = mutableMapOf<Long, Heard>()
    val listenings = linkedMapOf<String, Listening>()
    val sent = mutableListOf<Long>()
    val finished = mutableListOf<Long>()
    var broken = false
    var news: Heard? = null
    val entry = Entry(-book.id, "The Quiet Orchard", audiobookId = book.id, audio = Audio(durationMs = book.durationMs))
    val speaker = FakeSpeaker(test)
    val player = Player(this, test.backgroundScope) { START + test.currentTime }

    init {
        speaker.player = player
        player.speaker = speaker
    }

    val playing get() = assertNotNull(player.playing.value)

    override suspend fun sound(entry: Entry): Sound {
        if (broken) throw Refused(Problem.Unreachable)
        return Sound(entry.title, entry.byline, null, null, book.tracks { "$it" }, book.sections(), book.duration)
    }

    override suspend fun refresh() {
        news?.let { heard[book.id] = it }
    }

    override fun heard(audiobook: Long) = heard[audiobook]

    override fun save(
        listening: Listening,
        entry: Entry,
        send: Boolean,
    ) {
        listenings[listening.id] = listening
        heard[listening.audiobook] = Heard(listening.position, listening.fraction, listening.at)
        if (send) sent += listening.position
    }

    override fun finish(entry: Entry) {
        finished += entry.id
    }

    override var speed = 1f
}

private fun file(
    n: Int,
    minutes: Long,
) = Audiobook.File("Orchard/Part $n.mp3", "audio", 1000, minutes * MINUTE)

private val parts = Audiobook(8, 30 * MINUTE, files = listOf(file(1, 10), Audiobook.File("a.jpg", "cover", 1), file(2, 20)))
private val chapters =
    Audiobook(8, 30 * MINUTE, files = listOf(file(1, 30)), chapters = List(3) { Audiobook.Chapter("Chapter ${it + 1}", it * 10 * MINUTE) })

class PlayerTest {
    private fun playing(
        book: Audiobook = chapters,
        test: suspend TestScope.(Room) -> Unit,
    ) = runTest { test(Room(this, book)) }

    private fun TestScope.pass(time: Long) {
        advanceTimeBy(time)
        runCurrent()
    }

    @Test
    fun partsAreOneBook() =
        playing(parts) { room ->
            room.player.open(room.entry)
            pass(1)
            assertEquals(30 * MINUTE, room.playing.duration)
            assertEquals(listOf("Part 1" to 0L, "Part 2" to 10 * MINUTE), room.playing.sections.map { it.title to it.start })
            room.player.seek(10 * MINUTE + 5_000)
            assertEquals(1 to 5_000L, room.speaker.track to room.speaker.offset)
            assertEquals("Part 2", room.playing.section?.title)
            room.player.back()
            assertEquals(0 to 10 * MINUTE - 10_000, room.speaker.track to room.speaker.offset)
            room.player.nextSection()
            assertEquals(10 * MINUTE, room.playing.position)
            room.player.nextSection()
            assertEquals(10 * MINUTE, room.playing.position)
        }

    @Test
    fun whatWasHeardIsKept() =
        playing { room ->
            room.player.open(room.entry)
            pass(65_000)
            assertEquals(65, room.playing.position / 1000)
            assertEquals(listOf(60_000L), room.sent)
            room.player.toggle()
            pass(5 * MINUTE)
            assertEquals(65, room.playing.position / 1000)
            room.player.toggle()
            pass(30_000)
            room.player.close()
            assertNull(room.player.playing.value)
            val one = room.listenings.values.single()
            assertEquals(95, one.seconds)
            assertEquals(95, one.position / 1000)
            assertEquals(START / 1000, one.start / 1000)
            room.player.open(room.entry)
            pass(1)
            assertEquals(95, room.playing.position / 1000)
            pass(20 * MINUTE)
            assertEquals(2, room.listenings.size)
        }

    @Test
    fun timesAreShortAsOnAClock() = assertEquals(listOf("0:07", "12:30", "1:02:03"), listOf(7_900L, 750_000, 3_723_000).map(::clock))

    @Test
    fun speedChangesThePlaceAndNotTheTime() =
        playing { room ->
            room.player.setSpeed(2f)
            room.player.open(room.entry)
            pass(60_000)
            assertEquals(2f, room.playing.speed)
            assertEquals(120, room.playing.position / 1000)
            assertEquals(14, room.playing.left / MINUTE)
            room.player.close()
            assertEquals(
                60,
                room.listenings.values
                    .single()
                    .seconds,
            )
        }

    @Test
    fun itSleepsAfterAWhileOrAtTheEndOfAChapter() =
        playing { room ->
            room.player.open(room.entry)
            pass(1)
            room.player.sleepIn(15)
            pass(5 * MINUTE + 1000)
            assertEquals(10, room.playing.sleep?.minutes)
            pass(11 * MINUTE)
            assertEquals(false to null, room.playing.plays to room.playing.sleep)
            assertEquals(15, (room.playing.position + 500) / MINUTE)
            room.player.sleepAtEnd()
            room.player.play()
            pass(10 * MINUTE)
            assertEquals(false to null, room.playing.plays to room.playing.sleep)
            assertEquals("Chapter 2", room.playing.section?.title)
            room.player.nextSection()
            room.player.previousSection()
            assertEquals(10 * MINUTE, room.playing.position)
        }

    @Test
    fun aNewerPlaceFromAnotherDeviceWins() =
        playing { room ->
            room.heard[8] = Heard(3 * MINUTE, 0.1, START - 5000)
            room.news = Heard(12 * MINUTE, 0.4, START - 1000)
            room.player.open(room.entry)
            pass(10_000)
            assertEquals(12, room.playing.position / MINUTE)
            room.player.pause()
            room.heard[8] = Heard(20 * MINUTE, 0.6, START + 60_000)
            pass(2 * MINUTE)
            room.player.play()
            assertEquals(20, room.playing.position / MINUTE)
            room.player.pause()
            room.news = Heard(25 * MINUTE, 0.8, START + 6 * MINUTE)
            pass(30 * MINUTE)
            room.player.play()
            pass(1000)
            assertEquals(25, room.playing.position / MINUTE)
        }

    @Test
    fun theEndFinishesTheBookAndItStartsAgain() =
        playing { room ->
            room.player.open(room.entry, 29 * MINUTE)
            pass(50_000)
            room.player.ended()
            assertEquals(1.0, room.heard[8]?.fraction)
            assertEquals(listOf(-8L), room.finished)
            assertNull(room.player.playing.value)
            room.player.open(room.entry)
            pass(1000)
            assertEquals(0, room.playing.position / MINUTE)
        }

    @Test
    fun aBookThatCannotBeLoadedSaysWhy() =
        playing { room ->
            room.broken = true
            room.player.open(room.entry)
            assertEquals(true, room.playing.loads)
            pass(1)
            assertNull(room.player.playing.value)
            assertEquals(Problem.Unreachable, room.player.problem.value)
            room.broken = false
            room.player.open(room.entry)
            pass(1)
            assertNull(room.player.problem.value)
            assertEquals(true, room.playing.plays)
        }

    @Test
    fun aShortListShowsTheChaptersAround() {
        val chapters = List(10) { AudioChapter(it, "$it", it * MINUTE, (it + 1) * MINUTE) }
        val playing = Playing(Entry(-1, "The Quiet Orchard"), sections = chapters)

        fun shown(
            chapter: Int?,
            most: Int,
        ) = playing.copy(section = chapter?.let(chapters::get)).chapters(most).map { it.index }
        assertEquals((0..9).toList(), shown(5, 100))
        assertEquals((0..3).toList(), shown(null, 4))
        assertEquals((3..6).toList(), shown(5, 4))
        assertEquals((6..9).toList(), shown(9, 4))
    }

    @Test
    fun theSpeedGoesRound() {
        val playing = Playing(Entry(-1, "The Quiet Orchard"))
        assertEquals(1.1f, playing.nextSpeed)
        assertEquals(0.75f, playing.copy(speed = 3f).nextSpeed)
    }
}
