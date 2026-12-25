package app.shelfmark.android

import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaController
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionToken
import app.shelfmark.library.Player
import app.shelfmark.library.Sound
import app.shelfmark.library.Speaker
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import java.io.File
import androidx.media3.common.Player as Sounds

@OptIn(UnstableApi::class)
class PhoneSpeaker(
    private val context: Context,
    private val player: Player,
) : Speaker,
    Sounds.Listener {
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

    val controls: Sounds =
        object : ForwardingPlayer(sounds) {
            override fun seekBack() = player.back()

            override fun seekForward() = player.forward()

            override fun seekToPrevious() = player.back()

            override fun seekToNext() = player.forward()

            override fun seekToPreviousMediaItem() = player.back()

            override fun seekToNextMediaItem() = player.forward()

            override fun stop() = player.close()
        }

    override val track get() = sounds.currentMediaItemIndex
    override val offset get() = sounds.currentPosition

    override fun load(
        sound: Sound,
        track: Int,
        offset: Long,
        speed: Float,
    ) {
        web.setDefaultRequestProperties(sound.cookie?.let { mapOf("Cookie" to it) }.orEmpty())
        val about =
            MediaMetadata
                .Builder()
                .setTitle(sound.title)
                .setArtist(sound.byline)
                .setMediaType(MediaMetadata.MEDIA_TYPE_AUDIO_BOOK)
                .setArtworkUri(sound.cover?.let { Uri.fromFile(File(it)) })
                .build()
        val tracks =
            sound.tracks.map { track ->
                val source = if (track.source.startsWith('/')) Uri.fromFile(File(track.source)) else Uri.parse(track.source)
                MediaItem
                    .Builder()
                    .setUri(source)
                    .setMediaId(track.source)
                    .setMediaMetadata(about)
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
    }

    override fun onPlayerError(error: PlaybackException) = player.failed()
}

@OptIn(UnstableApi::class)
class ListeningService : MediaSessionService() {
    private lateinit var session: MediaSession

    override fun onCreate() {
        super.onCreate()
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        session =
            MediaSession
                .Builder(this, (application as ShelfmarkApp).library.speaker.controls)
                .setSessionActivity(open)
                .setCallback(Buttons(this))
                .build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        session.release()
        super.onDestroy()
    }
}

@OptIn(UnstableApi::class)
private class Buttons(
    context: Context,
) : MediaSession.Callback {
    private val buttons =
        listOf(
            CommandButton
                .Builder(CommandButton.ICON_SKIP_BACK_15)
                .setPlayerCommand(Sounds.COMMAND_SEEK_BACK)
                .setDisplayName(context.getString(R.string.back_15))
                .setSlots(CommandButton.SLOT_BACK)
                .build(),
            CommandButton
                .Builder(CommandButton.ICON_SKIP_FORWARD_30)
                .setPlayerCommand(Sounds.COMMAND_SEEK_FORWARD)
                .setDisplayName(context.getString(R.string.forward_30))
                .setSlots(CommandButton.SLOT_FORWARD)
                .build(),
        )

    override fun onConnectAsync(
        session: MediaSession,
        controller: MediaSession.ControllerInfo,
    ): ListenableFuture<MediaSession.ConnectionResult> {
        if (!session.isMediaNotificationController(controller)) return super.onConnectAsync(session, controller)
        val commands =
            MediaSession.ConnectionResult.DEFAULT_PLAYER_COMMANDS
                .buildUpon()
                .removeAll(
                    Sounds.COMMAND_SEEK_TO_PREVIOUS,
                    Sounds.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                    Sounds.COMMAND_SEEK_TO_NEXT,
                    Sounds.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                ).build()
        return Futures.immediateFuture(
            MediaSession.ConnectionResult
                .AcceptedResultBuilder(session, controller)
                .setMediaButtonPreferences(buttons)
                .setAvailablePlayerCommands(commands)
                .build(),
        )
    }
}
