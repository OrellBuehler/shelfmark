package app.shelfmark.android

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import app.shelfmark.library.Catalog
import app.shelfmark.library.Player
import app.shelfmark.library.Sound
import app.shelfmark.library.Speaker
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.MainScope
import java.io.File
import androidx.media3.common.Player as Sounds

@OptIn(UnstableApi::class)
class PhoneSpeaker(
    private val context: Context,
    private val catalog: Catalog,
) : Speaker,
    Sounds.Listener {
    private val player = catalog.player
    private val web = DefaultHttpDataSource.Factory()
    private val sounds =
        ExoPlayer
            .Builder(context, DefaultMediaSourceFactory(DefaultDataSource.Factory(context, web)))
            .setAudioAttributes(
                AudioAttributes
                    .Builder()
                    .setUsage(C.USAGE_MEDIA)
                    .setContentType(C.AUDIO_CONTENT_TYPE_SPEECH)
                    .build(),
                true,
            ).setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .setSeekBackIncrementMs(Player.BACK)
            .setSeekForwardIncrementMs(Player.FORWARD)
            .build()
            .also { it.addListener(this) }
    private var service: ListenableFuture<MediaController>? = null

    val controls = Controls(context, catalog, sounds, MainScope())

    override val track get() = sounds.currentMediaItemIndex
    override val offset get() = sounds.currentPosition

    override fun load(
        sound: Sound,
        track: Int,
        offset: Long,
        speed: Float,
    ) {
        web.setDefaultRequestProperties(sound.cookie?.let { mapOf("Cookie" to it) }.orEmpty())
        controls.cover = sound.cover
        val tracks =
            sound.tracks.map { track ->
                val source = if (track.source.startsWith('/')) Uri.fromFile(File(track.source)) else Uri.parse(track.source)
                MediaItem
                    .Builder()
                    .setUri(source)
                    .setMediaId(track.source)
                    .build()
            }
        sounds.setMediaItems(tracks, track, offset)
        sounds.setPlaybackSpeed(speed)
        sounds.prepare()
        if (service == null) {
            val token = SessionToken(context, ComponentName(context, ListeningService::class.java))
            service = MediaController.Builder(context, token).buildAsync()
        }
    }

    override fun play() = sounds.play()

    override fun pause() = sounds.pause()

    override fun seek(
        track: Int,
        offset: Long,
    ) = sounds.seekTo(track, offset)

    override fun setSpeed(speed: Float) = sounds.setPlaybackSpeed(speed)

    override fun stop() {
        sounds.pause()
        sounds.stop()
        sounds.clearMediaItems()
        controls.cover = null
        service?.let(MediaController::releaseFuture)
        service = null
    }

    override fun onEvents(
        sounds: Sounds,
        events: Sounds.Events,
    ) {
        val loads = sounds.playbackState == Sounds.STATE_BUFFERING
        if (events.containsAny(
                Sounds.EVENT_IS_PLAYING_CHANGED,
                Sounds.EVENT_PLAY_WHEN_READY_CHANGED,
                Sounds.EVENT_PLAYBACK_STATE_CHANGED,
            )
        ) {
            player.changed(plays = sounds.isPlaying || loads && sounds.playWhenReady, loads)
        }
        if (events.contains(Sounds.EVENT_POSITION_DISCONTINUITY)) player.moved()
        if (sounds.playbackState == Sounds.STATE_ENDED) player.ended()
        controls.refresh()
    }

    override fun onPlayerError(error: PlaybackException) = player.failed()
}
