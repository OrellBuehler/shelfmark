package app.shelfmark.android

import android.app.PendingIntent
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.CommandButton
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaButtonReceiver
import androidx.media3.session.MediaConstants
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaLibraryService.LibraryParams
import androidx.media3.session.MediaLibraryService.MediaLibrarySession
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSession.ConnectionResult
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionError
import androidx.media3.session.SessionResult
import app.shelfmark.library.CarAuthor
import app.shelfmark.library.CarLibrary
import app.shelfmark.library.CarTab
import app.shelfmark.library.Catalog
import app.shelfmark.library.Playing
import app.shelfmark.library.Ride
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.guava.future
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

private const val ROOT = "root"
private const val AUTHOR = "author/"
private const val BOOK = "book/"
private val SPEED = SessionCommand("app.shelfmark.speed", Bundle.EMPTY)

val MediaItem.ride get() = mediaId.takeIf { it.startsWith(BOOK) }?.removePrefix(BOOK)?.toLongOrNull()

@OptIn(UnstableApi::class)
class ListeningService : MediaLibraryService() {
    private val scope = MainScope()
    private lateinit var session: MediaLibrarySession

    override fun onCreate() {
        super.onCreate()
        val app = application as ShelfmarkApp
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        session =
            MediaLibrarySession
                .Builder(this, app.library.speaker.controls, Shelves(this, app.catalog, scope))
                .setSessionActivity(open)
                .setMediaButtonPreferences(buttons(app.catalog.player.playing.value))
                .setLibraryErrorReplicationMode(MediaLibrarySession.LIBRARY_ERROR_REPLICATION_MODE_FATAL)
                .build()
        scope.launch {
            app.catalog.player.playing
                .filterNotNull()
                .distinctUntilChangedBy { it.speed }
                .collect { session.setMediaButtonPreferences(buttons(it)) }
        }
        scope.launch {
            app.catalog.car.changes
                .drop(1)
                .collect { library ->
                    session.notifyChildrenChanged(ROOT, library?.tabs?.size ?: 0, null)
                    CarTab.entries.forEach { session.notifyChildrenChanged(it.name, library?.rides(it)?.size ?: 0, null) }
                }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        scope.cancel()
        session.release()
        super.onDestroy()
    }

    private fun buttons(now: Playing?) =
        listOfNotNull(
            CommandButton
                .Builder(CommandButton.ICON_SKIP_BACK_15)
                .setPlayerCommand(Player.COMMAND_SEEK_BACK)
                .setDisplayName(getString(R.string.back_15))
                .setSlots(CommandButton.SLOT_BACK)
                .build(),
            CommandButton
                .Builder(CommandButton.ICON_SKIP_FORWARD_30)
                .setPlayerCommand(Player.COMMAND_SEEK_FORWARD)
                .setDisplayName(getString(R.string.forward_30))
                .setSlots(CommandButton.SLOT_FORWARD)
                .build(),
            now?.let {
                CommandButton
                    .Builder(CommandButton.ICON_UNDEFINED)
                    .setCustomIconResId(picture(it.speed))
                    .setSessionCommand(SPEED)
                    .setDisplayName(getString(R.string.speed))
                    .setSlots(CommandButton.SLOT_OVERFLOW)
                    .build()
            },
        )

    private fun picture(speed: Float) =
        when (speed) {
            0.75f -> R.drawable.ic_speed_0_75
            1.1f -> R.drawable.ic_speed_1_1
            1.25f -> R.drawable.ic_speed_1_25
            1.5f -> R.drawable.ic_speed_1_5
            1.75f -> R.drawable.ic_speed_1_75
            2f -> R.drawable.ic_speed_2
            2.5f -> R.drawable.ic_speed_2_5
            3f -> R.drawable.ic_speed_3
            else -> R.drawable.ic_speed_1
        }
}

@OptIn(UnstableApi::class)
class PlayButtonReceiver : MediaButtonReceiver() {
    override fun shouldStartForegroundService(
        context: Context,
        intent: Intent,
    ): Boolean {
        val catalog = (context.applicationContext as ShelfmarkApp).catalog
        return runBlocking { catalog.car.load() }?.started?.isNotEmpty() == true
    }
}

@OptIn(UnstableApi::class)
private class Shelves(
    private val context: Context,
    private val catalog: Catalog,
    private val scope: CoroutineScope,
) : MediaLibrarySession.Callback {
    override fun onConnectAsync(
        session: MediaSession,
        controller: MediaSession.ControllerInfo,
    ): ListenableFuture<ConnectionResult> {
        val drives = session.isAutoCompanionController(controller) || session.isAutomotiveController(controller)
        val result = ConnectionResult.AcceptedResultBuilder(session, controller)
        if (drives || controller.isTrusted) {
            result.setAvailableSessionCommands(
                ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS
                    .buildUpon()
                    .add(SPEED)
                    .build(),
            )
        } else {
            result.setAvailableSessionCommands(ConnectionResult.DEFAULT_UNTRUSTED_SESSION_COMMANDS)
        }
        if (drives) {
            result.setAvailablePlayerCommands(ConnectionResult.DEFAULT_PLAYER_COMMANDS)
            scope.launch { if (catalog.account.value?.signedIn == true) catalog.refresh() }
        }
        if (session.isMediaNotificationController(controller)) {
            result.setAvailablePlayerCommands(
                ConnectionResult.DEFAULT_PLAYER_COMMANDS
                    .buildUpon()
                    .removeAll(
                        Player.COMMAND_SEEK_TO_PREVIOUS,
                        Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                        Player.COMMAND_SEEK_TO_NEXT,
                        Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                    ).build(),
            )
        }
        return Futures.immediateFuture(result.build())
    }

    override fun onCustomCommand(
        session: MediaSession,
        controller: MediaSession.ControllerInfo,
        customCommand: SessionCommand,
        args: Bundle,
    ): ListenableFuture<SessionResult> {
        if (customCommand != SPEED) return super.onCustomCommand(session, controller, customCommand, args)
        catalog.player.playing.value
            ?.let { catalog.player.setSpeed(it.nextSpeed) }
        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
    }

    override fun onGetLibraryRoot(
        session: MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        params: LibraryParams?,
    ): ListenableFuture<LibraryResult<MediaItem>> =
        Futures.immediateFuture(LibraryResult.ofItem(folder(ROOT, context.getString(R.string.app_name)), null))

    override fun onGetChildren(
        session: MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        parentId: String,
        page: Int,
        pageSize: Int,
        params: LibraryParams?,
    ) = answer { library -> LibraryResult.ofItemList(children(library, parentId).page(page, pageSize), params) }

    override fun onGetItem(
        session: MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        mediaId: String,
    ) = answer { library ->
        library.all
            .find { BOOK + it.entry.id == mediaId }
            ?.let { LibraryResult.ofItem(item(it), null) }
            ?: LibraryResult.ofError(SessionError.ERROR_BAD_VALUE)
    }

    override fun onSearch(
        session: MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        query: String,
        params: LibraryParams?,
    ) = answer { library ->
        session.notifySearchResultChanged(browser, query, library.find(query).size, params)
        LibraryResult.ofVoid()
    }

    override fun onGetSearchResult(
        session: MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        query: String,
        page: Int,
        pageSize: Int,
        params: LibraryParams?,
    ) = answer { library -> LibraryResult.ofItemList(library.find(query).map(::item).page(page, pageSize), params) }

    override fun onAddMediaItems(
        mediaSession: MediaSession,
        controller: MediaSession.ControllerInfo,
        mediaItems: List<MediaItem>,
    ): ListenableFuture<List<MediaItem>> =
        scope.future(Dispatchers.Default) {
            val library = catalog.car.load()
            mediaItems
                .mapNotNull { asked ->
                    if (asked.ride !=
                        null
                    ) {
                        asked
                    } else {
                        library?.find(asked.requestMetadata.searchQuery.orEmpty())?.firstOrNull()?.let(::item)
                    }
                }.also {
                    if (it.isEmpty()) {
                        mediaSession.sendError(SessionError(SessionError.ERROR_BAD_VALUE, context.getString(R.string.no_audiobook_found)))
                    }
                }
        }

    override fun onPlaybackResumption(
        mediaSession: MediaSession,
        controller: MediaSession.ControllerInfo,
        isForPlayback: Boolean,
    ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> =
        scope.future(Dispatchers.Default) {
            val last =
                catalog.car
                    .load()
                    ?.started
                    ?.firstOrNull() ?: throw UnsupportedOperationException()
            MediaSession.MediaItemsWithStartPosition(listOf(item(last)), 0, C.TIME_UNSET)
        }

    private fun <T : Any> answer(work: (CarLibrary) -> LibraryResult<T>): ListenableFuture<LibraryResult<T>> =
        scope.future(Dispatchers.Default) {
            val library = catalog.car.load()
            when {
                library != null -> work(library)

                catalog.account.value != null -> LibraryResult.ofError(SessionError.ERROR_IO)

                else ->
                    LibraryResult.ofError(
                        SessionError(SessionError.ERROR_SESSION_AUTHENTICATION_EXPIRED, context.getString(R.string.sign_in_for_car)),
                    )
            }
        }

    private fun children(
        library: CarLibrary,
        parent: String,
    ): List<MediaItem> =
        when {
            parent == ROOT -> library.tabs.map { folder(it.name, it.label, picture = picture(it)) }
            parent == CarTab.Authors.name -> library.authors.map(::folder)
            parent.startsWith(AUTHOR) ->
                library.authors
                    .find { AUTHOR + it.name == parent }
                    ?.rides
                    .orEmpty()
                    .map(::item)
            else ->
                CarTab.entries
                    .find { it.name == parent }
                    ?.let(library::rides)
                    .orEmpty()
                    .map(::item)
        }

    private fun List<MediaItem>.page(
        page: Int,
        size: Int,
    ) = ImmutableList.copyOf(drop(page * size).take(size))

    private fun folder(author: CarAuthor) = folder(AUTHOR + author.name, author.name, author.text)

    private fun folder(
        id: String,
        title: String,
        text: String? = null,
        picture: Uri? = null,
    ) = MediaItem
        .Builder()
        .setMediaId(id)
        .setMediaMetadata(
            MediaMetadata
                .Builder()
                .setTitle(title)
                .setDisplayTitle(title)
                .setSubtitle(text)
                .setArtworkUri(picture)
                .setMediaType(MediaMetadata.MEDIA_TYPE_FOLDER_AUDIO_BOOKS)
                .setIsBrowsable(true)
                .setIsPlayable(false)
                .build(),
        ).build()

    private fun item(ride: Ride): MediaItem {
        val status =
            when (ride.fraction) {
                0.0 -> MediaConstants.EXTRAS_VALUE_COMPLETION_STATUS_NOT_PLAYED
                1.0 -> MediaConstants.EXTRAS_VALUE_COMPLETION_STATUS_FULLY_PLAYED
                else -> MediaConstants.EXTRAS_VALUE_COMPLETION_STATUS_PARTIALLY_PLAYED
            }
        val progress =
            Bundle().apply {
                putInt(MediaConstants.EXTRAS_KEY_COMPLETION_STATUS, status)
                putDouble(MediaConstants.EXTRAS_KEY_COMPLETION_PERCENTAGE, ride.fraction)
            }
        return MediaItem
            .Builder()
            .setMediaId(BOOK + ride.entry.id)
            .setMediaMetadata(
                MediaMetadata
                    .Builder()
                    .setTitle(ride.entry.title)
                    .setDisplayTitle(ride.entry.title)
                    .setArtist(ride.entry.byline)
                    .setSubtitle(ride.text)
                    .setArtworkUri(CoverProvider.address(ride.entry))
                    .setMediaType(MediaMetadata.MEDIA_TYPE_AUDIO_BOOK)
                    .setIsBrowsable(false)
                    .setIsPlayable(true)
                    .setExtras(progress)
                    .build(),
            ).build()
    }

    private fun picture(tab: CarTab): Uri {
        val id =
            when (tab) {
                CarTab.Started -> R.drawable.ic_play
                CarTab.All -> R.drawable.ic_audio
                CarTab.Authors -> R.drawable.ic_person
                CarTab.Saved -> R.drawable.ic_download
            }
        return Uri
            .Builder()
            .scheme(ContentResolver.SCHEME_ANDROID_RESOURCE)
            .authority(context.packageName)
            .appendPath("drawable")
            .appendPath(context.resources.getResourceEntryName(id))
            .build()
    }
}
