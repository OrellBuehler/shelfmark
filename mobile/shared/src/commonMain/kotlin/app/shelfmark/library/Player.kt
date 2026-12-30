package app.shelfmark.library

import app.shelfmark.library.db.Listening
import app.shelfmark.reader.Place
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.time.Duration.Companion.milliseconds
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

private const val TICK = 500L
private const val SAVE = 10_000L
private const val SEND = 60_000L
private const val LONG_PAUSE = 600_000L
private const val APART = 2_000L
private const val NEAR_END = 30_000L
private const val LAST = 250L
private const val AT_START = 3_000L
private const val MINUTE = 60_000L
private const val BEFORE = 2
private val SPEEDS = listOf(0.75f, 1f, 1.1f, 1.25f, 1.5f, 1.75f, 2f, 2.5f, 3f)

class Track(
    val source: String,
    val start: Long,
    val duration: Long,
)

class Sound(
    val title: String,
    val byline: String,
    val cover: String?,
    val cookie: String?,
    val tracks: List<Track>,
    internal val sections: List<AudioChapter>,
    internal val duration: Long,
)

interface Speaker {
    val track: Int
    val offset: Long

    fun load(
        sound: Sound,
        track: Int,
        offset: Long,
        speed: Float,
    )

    fun play()

    fun pause()

    fun seek(
        track: Int,
        offset: Long,
    )

    fun setSpeed(speed: Float)

    fun stop()
}

data class Playing(
    val entry: Entry,
    val position: Long = 0,
    val duration: Long = 0,
    val sections: List<AudioChapter> = emptyList(),
    val section: AudioChapter? = null,
    val plays: Boolean = false,
    val loads: Boolean = true,
    val speed: Float = 1f,
    val sleep: Sleep? = null,
) {
    val fraction get() = if (duration > 0) (position.toDouble() / duration).coerceIn(0.0, 1.0) else 0.0
    val left get() = ((duration - position) / speed).toLong().coerceAtLeast(0)
    val book get() = -(entry.audiobookId ?: 0)
    val nextSpeed get() = SPEEDS.firstOrNull { it > speed } ?: SPEEDS.first()
    val here get() = Quote(Place("$position", 0.0, fraction), "", "", "", section?.title)

    fun chapters(most: Int): List<AudioChapter> {
        val first = ((section?.index ?: 0) - BEFORE).coerceAtMost(sections.size - most).coerceAtLeast(0)
        return sections.drop(first).take(most)
    }
}

data class Sleep(
    val minutes: Int?,
    internal val until: Long? = null,
    internal val section: Int? = null,
)

internal interface Recorder {
    suspend fun sound(entry: Entry): Sound

    suspend fun refresh()

    fun heard(audiobook: Long): Heard?

    fun save(
        listening: Listening,
        entry: Entry,
        send: Boolean,
    )

    fun finish(entry: Entry)

    var speed: Float
}

class Player internal constructor(
    private val recorder: Recorder,
    private val scope: CoroutineScope,
    private val now: () -> Long,
) {
    var speaker: Speaker? = null
    private val current = MutableStateFlow<Playing?>(null)
    private val trouble = MutableStateFlow<Problem?>(null)
    private var sound: Sound? = null
    private var session: Listening? = null
    private var listened = 0L
    private var ticked = 0L
    private var saved = 0L
    private var sent = 0L
    private var opening: Job? = null
    private var ticking: Job? = null

    val playing: StateFlow<Playing?> = current.asStateFlow()
    val problem: StateFlow<Problem?> = trouble.asStateFlow()
    val speeds = SPEEDS
    val place: Long?
        get() {
            val speaker = speaker ?: return null
            return sound?.tracks?.getOrNull(speaker.track)?.let { it.start + speaker.offset }
        }

    fun open(
        entry: Entry,
        at: Long? = null,
    ) {
        val audiobook = entry.audiobookId ?: return
        if (current.value?.entry?.audiobookId == audiobook && sound != null) {
            at?.let(::seek)
            return play()
        }
        close()
        current.value = Playing(entry, speed = recorder.speed)
        opening =
            scope.launch {
                try {
                    val found = recorder.sound(entry)
                    if (at == null) recorder.refresh()
                    start(found, at ?: recorder.heard(audiobook)?.position ?: 0)
                } catch (refused: Refused) {
                    current.value = null
                    trouble.value = refused.problem
                }
            }
    }

    private fun start(
        found: Sound,
        at: Long,
    ) {
        sound = found
        listened = 0
        val position = at.takeIf { found.duration == 0L || it < found.duration - NEAR_END } ?: 0
        current.update { it?.copy(duration = found.duration, sections = found.sections)?.at(position) }
        val (track, offset) = locate(position)
        speaker?.load(found, track, offset, recorder.speed)
        speaker?.play()
    }

    fun toggle() = if (current.value?.plays == true) pause() else play()

    fun play() {
        speaker?.play()
    }

    fun pause() {
        speaker?.pause()
    }

    fun seek(position: Long) {
        val now = current.value ?: return
        if (sound == null) return
        val target = position.coerceIn(0, maxOf(0, now.duration - LAST))
        val (track, offset) = locate(target)
        speaker?.seek(track, offset)
        val next = now.at(target)
        current.value = if (now.sleep?.section == null) next else next.copy(sleep = next.end)
        save(send = true)
    }

    fun back() = skip(-BACK)

    fun forward() = skip(FORWARD)

    private fun skip(by: Long) {
        current.value?.let { seek(it.position + by) }
    }

    fun previousSection() {
        val now = current.value ?: return
        val section = now.section ?: return seek(0)
        val first = now.position - section.start > AT_START || section.index == 0
        seek(if (first) section.start else now.sections[section.index - 1].start)
    }

    fun nextSection() {
        val now = current.value ?: return
        now.sections.getOrNull((now.section?.index ?: -1) + 1)?.let { seek(it.start) }
    }

    fun setSpeed(speed: Float) {
        recorder.speed = speed
        current.update { it?.copy(speed = speed) }
        speaker?.setSpeed(speed)
    }

    fun sleepIn(minutes: Int?) = current.update { it?.copy(sleep = minutes?.let { Sleep(minutes, until = now() + minutes * MINUTE) }) }

    fun sleepAtEnd() = current.update { it?.copy(sleep = it.end) }

    private val Playing.end get() = section?.let { Sleep(null, section = it.index) }

    fun close() {
        opening?.cancel()
        if (sound != null) {
            if (current.value?.plays == true) tick()
            save(send = true)
        }
        stop()
    }

    private fun stop() {
        if (sound != null) speaker?.stop()
        ticking?.cancel()
        ticking = null
        sound = null
        session = null
        current.value = null
        trouble.value = null
    }

    fun changed(
        plays: Boolean,
        loads: Boolean,
    ) {
        val before = current.value ?: return
        if (sound == null) return
        if (before.plays && !plays) tick()
        current.update { it?.copy(plays = plays, loads = loads) }
        if (plays && !before.plays) begin()
        if (before.plays && !plays) {
            ticking?.cancel()
            save(send = true)
        }
    }

    fun ended() {
        val now = current.value ?: return
        if (sound == null) return
        current.value = now.at(now.duration)
        save(send = true)
        recorder.finish(now.entry)
        stop()
    }

    fun moved() {
        if (sound == null || current.value?.plays != false) return
        tick()
        save(send = true)
    }

    fun failed() {
        close()
        trouble.value = Problem.Failed
    }

    fun dismiss() {
        trouble.value = null
    }

    private fun begin() {
        val playing = current.value ?: return
        val paused = now() - ticked
        val last = session
        ticked = now()
        saved = ticked
        sent = ticked
        adopt(last)
        if (last != null && paused > LONG_PAUSE) {
            session = null
            listened = 0
            scope.launch {
                recorder.refresh()
                if (current.value?.entry?.id == playing.entry.id) adopt(last)
            }
        }
        ticking?.cancel()
        ticking =
            scope.launch {
                while (true) {
                    delay(TICK.milliseconds)
                    tick()
                }
            }
    }

    private fun adopt(last: Listening?) {
        val heard = recorder.heard(last?.audiobook ?: return) ?: return
        if (heard.at > last.at && abs(heard.position - last.position) > APART) seek(heard.position)
    }

    private fun tick() {
        val before = current.value ?: return
        val place = place ?: return
        val time = now()
        if (before.plays && !before.loads) listened += (time - ticked).coerceIn(0, 4 * TICK)
        ticked = time
        val next = before.at(place)
        val sleep = next.sleep
        val over = sleep?.section?.let { next.position >= next.sections[it].end - TICK } == true || sleep?.until?.let { time >= it } == true
        val left = sleep?.until?.let { ((it - time + MINUTE - 1) / MINUTE).toInt() }
        current.value = next.copy(sleep = if (over) null else sleep?.copy(minutes = left))
        if (over) {
            pause()
        } else if (time - saved >= SAVE) {
            save(send = time - sent >= SEND)
        }
    }

    @OptIn(ExperimentalUuidApi::class)
    private fun save(send: Boolean) {
        val playing = current.value ?: return
        val audiobook = playing.entry.audiobookId ?: return
        val time = now()
        val before = session
        val next =
            Listening(
                id = before?.id ?: Uuid.random().toHexString(),
                audiobook = audiobook,
                start = before?.start ?: (time - listened),
                at = maxOf(time, (recorder.heard(audiobook)?.at ?: 0) + 1),
                seconds = listened / 1000,
                position = playing.position,
                fraction = playing.fraction,
            )
        session = next
        saved = time
        if (send) sent = time
        recorder.save(next, playing.entry, send)
    }

    private fun Playing.at(position: Long) = copy(position = position, section = sections.lastOrNull { it.start <= position })

    private fun locate(position: Long): Pair<Int, Long> {
        val tracks = sound?.tracks.orEmpty()
        val track = tracks.indexOfLast { it.start <= position }.coerceAtLeast(0)
        return track to position - (tracks.getOrNull(track)?.start ?: 0)
    }

    companion object {
        const val BACK = 15_000L
        const val FORWARD = 30_000L
    }
}
