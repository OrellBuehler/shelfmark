package app.shelfmark.android

import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.os.PowerManager
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaController
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionToken
import app.shelfmark.library.Catalog
import app.shelfmark.reader.Book
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import java.io.File

private const val NOTIFICATION = 1002
private const val COVER = 800

@OptIn(UnstableApi::class)
class VoiceControls(
    private val context: Context,
    private val catalog: Catalog,
) : SimpleBasePlayer(Looper.getMainLooper()) {
    private val awake =
        context
            .getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "shelfmark:voice")
            .apply { setReferenceCounted(false) }
    private val commands =
        Player.Commands
            .Builder()
            .addAll(
                COMMAND_PLAY_PAUSE,
                COMMAND_STOP,
                COMMAND_SEEK_TO_NEXT,
                COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                COMMAND_SEEK_TO_PREVIOUS,
                COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                COMMAND_GET_CURRENT_MEDIA_ITEM,
                COMMAND_GET_TIMELINE,
                COMMAND_GET_METADATA,
                COMMAND_GET_AUDIO_ATTRIBUTES,
            ).build()
    private val sound =
        AudioAttributes
            .Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_SPEECH)
            .build()
    private var voice: ReadAloud? = null
    private var about = MediaMetadata.EMPTY
    private var service: ListenableFuture<MediaController>? = null

    suspend fun follow(
        voice: ReadAloud,
        book: Book,
    ): Unit =
        coroutineScope {
            val entry = catalog.find(book.id)
            this@VoiceControls.voice = voice
            about =
                MediaMetadata
                    .Builder()
                    .setTitle(book.title)
                    .setArtist(entry?.byline)
                    .setMediaType(MediaMetadata.MEDIA_TYPE_AUDIO_BOOK)
                    .build()
            launch {
                val cover = entry?.let { catalog.cover(it, COVER) } ?: return@launch
                about = about.buildUpon().setArtworkUri(Uri.fromFile(File(cover))).build()
                invalidateState()
            }
            try {
                voice.speech.collect(::changed)
            } finally {
                this@VoiceControls.voice = null
                changed(Speech.Off)
            }
        }

    private fun changed(speech: Speech) {
        if (speech == Speech.Playing) awake.acquire() else awake.release()
        invalidateState()
        if (speech == Speech.Playing && service == null) {
            val token = SessionToken(context, ComponentName(context, ReadingService::class.java))
            service = MediaController.Builder(context, token).buildAsync()
        }
        if (speech == Speech.Off) {
            service?.let(MediaController::releaseFuture)
            service = null
        }
    }

    override fun getState(): State {
        val state = State.Builder().setAvailableCommands(commands).setAudioAttributes(sound)
        val speech = voice?.speech?.value ?: Speech.Off
        if (speech == Speech.Off) return state.build()
        val item = MediaItem.Builder().setMediaMetadata(about).build()
        return state
            .setPlaylist(listOf(MediaItemData.Builder(NOTIFICATION).setMediaItem(item).build()))
            .setPlaybackState(STATE_READY)
            .setPlayWhenReady(speech == Speech.Playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .build()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (playWhenReady) voice?.play() else voice?.pause()
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(
        mediaItemIndex: Int,
        positionMs: Long,
        seekCommand: Int,
    ): ListenableFuture<*> {
        when (seekCommand) {
            COMMAND_SEEK_TO_NEXT, COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> voice?.next()
            else -> voice?.previous()
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleStop(): ListenableFuture<*> {
        voice?.stop()
        return Futures.immediateVoidFuture()
    }
}

@OptIn(UnstableApi::class)
class ReadingService : MediaSessionService() {
    private lateinit var session: MediaSession

    override fun onCreate() {
        super.onCreate()
        setMediaNotificationProvider(DefaultMediaNotificationProvider.Builder(this).setNotificationId(NOTIFICATION).build())
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        session =
            MediaSession
                .Builder(this, (application as ShelfmarkApp).library.voice)
                .setId("voice")
                .setSessionActivity(open)
                .build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        session.release()
        super.onDestroy()
    }
}
