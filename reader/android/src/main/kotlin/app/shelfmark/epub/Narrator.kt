package app.shelfmark.epub

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.PlaybackParams
import android.os.Handler
import android.os.Looper
import java.io.File
import java.io.IOException
import kotlin.math.abs
import kotlin.math.roundToLong

private const val TICK = 40L
private const val FOLLOW = 400L
private const val SEAM = 0.25

class Narrator(
    private val view: PagesView,
) {
    var speed = 1f
        set(value) {
            if (field == value) return
            field = value
            val (part, voice) = part to voice
            when {
                !isPlaying -> Unit
                player?.isPlaying == true -> player?.playbackParams = params()
                speaks && part != null -> voice?.say(part, voice.at, value)
            }
        }
    var skip = Skip()
    var color = 0xFFE066u
    var onChange: (Part?, Boolean) -> Unit = { _, _ -> }
    var onError: (Exception) -> Unit = {}

    var part: Part? = null
        private set
    var isPlaying = false
        private set

    private val context = view.context.applicationContext
    private val folder = File(context.cacheDir, "sounds")
    private val main = Handler(Looper.getMainLooper())
    private val audio = context.getSystemService(AudioManager::class.java)
    private val attributes =
        AudioAttributes
            .Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build()
    private val focus =
        AudioFocusRequest
            .Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attributes)
            .setWillPauseWhenDucked(true)
            .setOnAudioFocusChangeListener(::focusChanged)
            .build()
    private val unplugged =
        object : BroadcastReceiver() {
            override fun onReceive(
                context: Context,
                intent: Intent,
            ) = pause()
        }

    private var turn = 0
    private var alone = false
    private var speaks = false
    private var interrupted = false
    private var next: Result<Part?>? = null
    private var ended = false
    private var followed = 0L

    private var voice: Voice? = null
    private var player: MediaPlayer? = null
    private var source: String? = null
    private var isReady = false
    private val watch = Runnable { tick() }

    init {
        folder.deleteRecursively()
        view.narrator = this
    }

    fun play() {
        if (isPlaying) return
        val last = part ?: return start()
        if (alone) return say(last, alone = true, resumes = true)
        view.shows(last) { if (it) say(last, resumes = true) else start() }
    }

    fun pause() {
        interrupted = false
        if (!isPlaying) return
        rest()
        audio.abandonAudioFocusRequest(focus)
        onChange(part, false)
    }

    fun stop() {
        pause()
        turn++
        part = null
        view.speak(null, color)
        onChange(null, false)
    }

    fun next() = jump { book, part -> book.partAfter(part, skip) }

    fun previous() = jump { book, part -> book.partBefore(part, skip) }

    fun leave() = jump { book, part -> book.partOutside(part, skip) }

    fun close() {
        if (isPlaying) rest()
        turn++
        audio.abandonAudioFocusRequest(focus)
        player?.release()
        player = null
        voice?.close()
        voice = null
        folder.deleteRecursively()
    }

    internal fun toggle(sound: Part) {
        val isSame = alone && part?.range == sound.range
        if (isSame && isPlaying) pause() else say(sound, alone = true, resumes = isSame)
    }

    internal fun moved() {
        val part = part ?: return
        if (isPlaying && !alone) view.shows(part) { if (!it && isPlaying) start() }
    }

    private fun start() =
        view.firstPart(skip) {
            if (it == null) stop() else say(it)
        }

    private fun jump(to: (EpubReader, Part) -> Part?) {
        val part = part ?: return
        view.query({ to(it, part) }) { found -> found?.let(::say) }
    }

    private fun say(
        part: Part,
        alone: Boolean = false,
        resumes: Boolean = false,
    ) {
        if (!isPlaying) {
            audio.requestAudioFocus(focus)
            context.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        }
        turn++
        isPlaying = true
        interrupted = false
        ended = false
        this.part = part
        this.alone = alone
        speaks = false
        main.removeCallbacks(watch)
        view.speak(part, color)
        onChange(part, true)
        prepareNext(part)
        val clip = part.clip ?: return speak(part, resumes)
        voice?.stop()
        val current = turn
        view.query({ it.saveSound(clip.path, folder.path, false) }) { path ->
            when {
                current != turn -> Unit
                path != null -> play(path, clip, resumes)
                part.text.isNotEmpty() -> speak(part, resumes = false)
                else -> end()
            }
        }
    }

    private fun prepareNext(part: Part) {
        next = null
        if (alone) return
        val current = turn
        view.query({ book ->
            runCatching {
                book.partAfter(part, skip)?.also { after ->
                    after.clip?.let { runCatching { book.saveSound(it.path, folder.path, false) } }
                }
            }
        }) { found ->
            if (current != turn) return@query
            next = found
            if (ended) goOn()
        }
    }

    private fun end() {
        ended = true
        main.removeCallbacks(watch)
        val (clip, after) = part?.clip to next?.getOrNull()?.clip
        val goesOn = clip != null && after?.path == clip.path && abs(after.start - (clip.end ?: -1.0)) < SEAM
        if (!goesOn && player?.isPlaying == true) player?.pause()
        if (alone) return stop()
        if (next != null) goOn()
    }

    private fun goOn() {
        val found = next ?: return
        found.exceptionOrNull()?.let { fail(it as? Exception ?: throw it) }
        val after = found.getOrNull()
        if (after == null) stop() else say(after)
    }

    private fun fail(error: Exception) {
        pause()
        onError(error)
    }

    private fun rest() {
        turn++
        isPlaying = false
        main.removeCallbacks(watch)
        context.unregisterReceiver(unplugged)
        if (player?.isPlaying == true) player?.pause()
        voice?.stop()
    }

    private fun focusChanged(change: Int) {
        when {
            change > 0 -> if (interrupted) play()

            isPlaying -> {
                rest()
                interrupted = change != AudioManager.AUDIOFOCUS_LOSS
                onChange(part, false)
            }
        }
    }

    private fun speak(
        part: Part,
        resumes: Boolean,
    ) {
        speaks = true
        if (player?.isPlaying == true) player?.pause()
        val voice =
            voice ?: Voice(context, ::end) { fail(IOException("no voice can read this text")) }.also { voice = it }
        voice.say(part, if (resumes) voice.at.coerceIn(0, part.text.length) else 0, speed)
        main.postDelayed(watch, TICK)
    }

    private fun play(
        path: String,
        clip: Clip,
        resumes: Boolean,
    ) {
        val player = player
        if (player == null || path != source) return load(path, clip)
        if (!isReady) return
        val at = player.currentPosition / 1000.0
        val isInside = at >= clip.start && at < (clip.end ?: Double.MAX_VALUE)
        when {
            resumes && isInside -> go(player)
            player.isPlaying && abs(at - clip.start) < SEAM -> tick()
            else -> player.seekTo((clip.start * 1000).roundToLong(), MediaPlayer.SEEK_CLOSEST)
        }
    }

    private fun load(
        path: String,
        clip: Clip,
    ) {
        player?.release()
        source = path
        isReady = false
        val player = MediaPlayer()
        this.player = player
        player.setAudioAttributes(attributes)
        player.setOnPreparedListener {
            isReady = true
            val start = part?.clip?.takeIf { source == path }?.start ?: clip.start
            if (start > 0) it.seekTo((start * 1000).roundToLong(), MediaPlayer.SEEK_CLOSEST) else go(it)
        }
        player.setOnSeekCompleteListener(::go)
        player.setOnCompletionListener { if (isPlaying && !speaks && !ended) end() }
        player.setOnErrorListener { _, what, extra ->
            source = null
            fail(IOException("the sound can't be played ($what, $extra)"))
            true
        }
        try {
            player.setDataSource(path)
            player.prepareAsync()
        } catch (error: IOException) {
            source = null
            fail(error)
        }
    }

    private fun params() = PlaybackParams().setSpeed(speed).setPitch(1f)

    private fun go(player: MediaPlayer) {
        if (!isPlaying || speaks || player !== this.player) return
        player.start()
        player.playbackParams = params()
        tick()
    }

    private fun tick() {
        main.removeCallbacks(watch)
        val part = part ?: return
        val (at, start, end) =
            if (speaks) {
                Triple(voice?.at?.toDouble() ?: 0.0, 0.0, part.text.length.toDouble())
            } else {
                val (player, clip) = (player ?: return) to (part.clip ?: return)
                Triple(player.currentPosition / 1000.0, clip.start, clip.end ?: (player.duration / 1000.0))
            }
        if (!speaks && part.clip?.end != null && at >= end) return end()
        val now = System.currentTimeMillis()
        if (!alone && now - followed > FOLLOW) {
            followed = now
            view.follow(part, (at - start) / (end - start).coerceAtLeast(0.001))
        }
        main.postDelayed(watch, TICK)
    }
}
