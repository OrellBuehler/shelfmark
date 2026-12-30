package app.shelfmark.android

import android.content.Context
import android.net.Uri
import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import app.shelfmark.library.Catalog
import app.shelfmark.library.Playing
import app.shelfmark.library.duration
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import java.io.File
import app.shelfmark.library.Player as Listener

@OptIn(UnstableApi::class)
class Controls(
    private val context: Context,
    private val catalog: Catalog,
    private val sounds: Player,
    scope: CoroutineScope,
) : SimpleBasePlayer(Looper.getMainLooper()) {
    private val listener = catalog.player
    private val commands =
        Player.Commands
            .Builder()
            .addAll(
                COMMAND_PLAY_PAUSE,
                COMMAND_PREPARE,
                COMMAND_STOP,
                COMMAND_SEEK_TO_DEFAULT_POSITION,
                COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
                COMMAND_SEEK_TO_MEDIA_ITEM,
                COMMAND_SEEK_BACK,
                COMMAND_SEEK_FORWARD,
                COMMAND_SEEK_TO_NEXT,
                COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                COMMAND_SEEK_TO_PREVIOUS,
                COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                COMMAND_SET_SPEED_AND_PITCH,
                COMMAND_SET_MEDIA_ITEM,
                COMMAND_GET_CURRENT_MEDIA_ITEM,
                COMMAND_GET_TIMELINE,
                COMMAND_GET_METADATA,
                COMMAND_GET_AUDIO_ATTRIBUTES,
            ).build()
    private var chapters = emptyList<MediaItemData>()
    private var listed: List<Any?>? = null
    private val failure by lazy {
        PlaybackException(context.getString(R.string.cannot_play), null, PlaybackException.ERROR_CODE_IO_UNSPECIFIED)
    }
    var cover: String? = null

    init {
        scope.launch {
            combine(listener.playing, listener.problem) { now, problem ->
                listOf(now?.entry?.id, now?.section?.index, now?.sections, now?.speed, problem)
            }.distinctUntilChanged().collect { invalidateState() }
        }
    }

    fun refresh() = invalidateState()

    override fun getState(): State {
        val state =
            State
                .Builder()
                .setAvailableCommands(commands)
                .setAudioAttributes(sounds.audioAttributes)
                .setSeekBackIncrementMs(Listener.BACK)
                .setSeekForwardIncrementMs(Listener.FORWARD)
        val now = listener.playing.value ?: return state.setPlayerError(failure.takeIf { listener.problem.value != null }).build()
        val place = listener.place
        val ready = place != null && sounds.playbackState == STATE_READY
        return state
            .setPlaylist(chapters(now))
            .setCurrentMediaItemIndex(now.section?.index ?: 0)
            .setContentPositionMs(((place ?: now.position) - (now.section?.start ?: 0)).coerceAtLeast(0))
            .setPlaybackParameters(PlaybackParameters(now.speed))
            .setPlaybackState(if (ready) STATE_READY else STATE_BUFFERING)
            .setPlaybackSuppressionReason(sounds.playbackSuppressionReason)
            .setPlayWhenReady(place == null || sounds.playWhenReady, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .build()
    }

    private fun chapters(now: Playing): List<MediaItemData> {
        val list = listOf(now.entry.id, now.sections, now.duration, cover)
        if (list == listed) return chapters
        val whole = listOf(Triple(now.entry.title, now.entry.byline, now.duration))
        val rows = now.sections.map { Triple(it.title, duration((it.end - it.start) / 1000), it.end - it.start) }.ifEmpty { whole }
        listed = list
        chapters =
            rows.mapIndexed { n, (title, text, length) ->
                val about =
                    MediaMetadata
                        .Builder()
                        .setTitle(now.entry.title)
                        .setArtist(if (now.sections.isEmpty()) now.entry.byline else title)
                        .setAlbumTitle(now.entry.byline)
                        .setMediaType(MediaMetadata.MEDIA_TYPE_AUDIO_BOOK)
                        .setArtworkUri(cover?.let { Uri.fromFile(File(it)) })
                        .build()
                val row =
                    MediaMetadata
                        .Builder()
                        .setTitle(title)
                        .setDisplayTitle(title)
                        .setSubtitle(text)
                        .build()
                MediaItemData
                    .Builder("${now.entry.id}/$n")
                    .setMediaItem(
                        MediaItem
                            .Builder()
                            .setMediaId("${now.entry.id}/$n")
                            .setMediaMetadata(row)
                            .build(),
                    ).setMediaMetadata(about)
                    .setDurationUs(if (length > 0) length * 1000 else C.TIME_UNSET)
                    .setIsSeekable(true)
                    .build()
            }
        return chapters
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (playWhenReady && listener.playing.value != null) listener.play() else listener.pause()
        return Futures.immediateVoidFuture()
    }

    override fun handlePrepare(): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handleStop(): ListenableFuture<*> {
        listener.close()
        return Futures.immediateVoidFuture()
    }

    override fun handleSetPlaybackParameters(playbackParameters: PlaybackParameters): ListenableFuture<*> {
        listener.setSpeed(playbackParameters.speed)
        return Futures.immediateVoidFuture()
    }

    override fun handleSetMediaItems(
        mediaItems: List<MediaItem>,
        startIndex: Int,
        startPositionMs: Long,
    ): ListenableFuture<*> {
        mediaItems.firstNotNullOfOrNull { it.ride }?.let(catalog::find)?.let { listener.open(it) }
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(
        mediaItemIndex: Int,
        positionMs: Long,
        seekCommand: Int,
    ): ListenableFuture<*> {
        when (seekCommand) {
            COMMAND_SEEK_BACK, COMMAND_SEEK_TO_PREVIOUS, COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> {
                listener.back()
            }

            COMMAND_SEEK_FORWARD, COMMAND_SEEK_TO_NEXT, COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> {
                listener.forward()
            }

            else -> {
                val start =
                    listener.playing.value
                        ?.sections
                        ?.getOrNull(mediaItemIndex)
                        ?.start ?: 0
                listener.seek(start + if (positionMs == C.TIME_UNSET) 0 else positionMs)
            }
        }
        return Futures.immediateVoidFuture()
    }
}
