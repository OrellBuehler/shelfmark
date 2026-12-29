package app.shelfmark.android

import android.app.SearchManager
import android.content.ComponentName
import android.content.Intent
import android.graphics.BitmapFactory
import android.media.MediaMetadata
import android.media.browse.MediaBrowser
import android.media.session.MediaController
import android.media.session.PlaybackState
import android.os.SystemClock
import android.provider.MediaStore
import androidx.test.uiautomator.By
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.FileNotFoundException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

class CarTest : PhoneTest() {
    private val app = instrumentation.targetContext.applicationContext as ShelfmarkApp
    private val player = app.catalog.player

    @Test
    fun audiobooksAreFoundAndPlayedInTheCar() {
        openLibrary()
        val browser = connect()
        assertTrue(browser.titles(browser.root).containsAll(listOf("Continue", "Audiobooks", "Authors")))
        assertTrue(browser.titles("Started").contains("Songs of the Estuary"))
        assertEquals(listOf("The Quiet Orchard", "Songs of the Estuary"), browser.titles("All"))
        assertEquals(listOf("Songs of the Estuary"), browser.titles("author/Nora Lindqvist"))

        val place =
            app.catalog.heard.value[2]
                ?.position ?: 0
        val controller = MediaController(app, browser.sessionToken)
        val keys = controller.transportControls
        try {
            keys.playFromSearch("songs of the estuary by nora lindqvist", null)
            until { controller.playbackState?.state == PlaybackState.STATE_PLAYING }
            assertEquals("Songs of the Estuary", controller.text(MediaMetadata.METADATA_KEY_TITLE))
            assertEquals(listOf("Songs of the Estuary 1", "Songs of the Estuary 2"), controller.queue?.map { it.description.title })
            keys.skipToQueueItem(controller.queue!![1].queueId)
            until { controller.text(MediaMetadata.METADATA_KEY_ARTIST) == "Songs of the Estuary 2" }
            keys.skipToQueueItem(controller.queue!![0].queueId)
            until { controller.text(MediaMetadata.METADATA_KEY_ARTIST) == "Songs of the Estuary 1" }

            val actions = controller.playbackState!!.customActions
            assertEquals(listOf("Back 15 seconds", "Forward 30 seconds", "Speed"), actions.map { it.name })
            keys.sendCustomAction(actions.last(), null)
            until { controller.playbackState?.playbackSpeed == 1.1f }
            keys.pause()
            until { controller.playbackState?.state == PlaybackState.STATE_PAUSED }
            keys.playFromMediaId("book/-2", null)
            until { controller.playbackState?.state == PlaybackState.STATE_PLAYING }
        } finally {
            instrumentation.runOnMainSync {
                player.setSpeed(1f)
                player.seek(place)
                player.close()
                browser.disconnect()
            }
        }
    }

    @Test
    fun aSpokenAudiobookPlays() {
        openLibrary()
        val place =
            app.catalog.heard.value[2]
                ?.position ?: 0
        val asked =
            Intent(MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH)
                .setPackage(app.packageName)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(SearchManager.QUERY, "songs of the estuary")
        app.startActivity(asked)
        find(By.desc("Pause"))
        shot("car-1-spoken")
        instrumentation.runOnMainSync {
            player.seek(place)
            player.close()
        }
    }

    @Test
    fun onlyTheCarGetsCovers() {
        openLibrary()
        val cover = CoverProvider.address(app.catalog.find(1)!!)!!
        assertNotNull(app.contentResolver.openInputStream(cover).use { BitmapFactory.decodeStream(it) })
        val guess = cover.buildUpon().path("/guess/1").build()
        assertThrows(FileNotFoundException::class.java) { app.contentResolver.openInputStream(guess) }
    }

    private fun connect(): MediaBrowser {
        val connected = CompletableFuture<Unit>()
        lateinit var browser: MediaBrowser
        instrumentation.runOnMainSync {
            val events =
                object : MediaBrowser.ConnectionCallback() {
                    override fun onConnected() {
                        connected.complete(Unit)
                    }

                    override fun onConnectionFailed() {
                        connected.completeExceptionally(IllegalStateException("The car got no connection"))
                    }
                }
            browser = MediaBrowser(app, ComponentName(app, ListeningService::class.java), events, null)
            browser.connect()
        }
        connected.get(30, TimeUnit.SECONDS)
        return browser
    }

    private fun MediaBrowser.titles(parent: String): List<CharSequence?> {
        val found = CompletableFuture<List<CharSequence?>>()
        val events =
            object : MediaBrowser.SubscriptionCallback() {
                override fun onChildrenLoaded(
                    parentId: String,
                    children: List<MediaBrowser.MediaItem>,
                ) {
                    found.complete(children.map { it.description.title })
                }

                override fun onError(parentId: String) {
                    found.completeExceptionally(IllegalStateException("The car got no list for $parentId"))
                }
            }
        subscribe(parent, events)
        return found.get(30, TimeUnit.SECONDS).also { unsubscribe(parent) }
    }

    private fun MediaController.text(key: String) = metadata?.getString(key)

    private fun until(done: () -> Boolean) {
        val end = SystemClock.uptimeMillis() + 30_000
        while (!done()) {
            if (SystemClock.uptimeMillis() > end) {
                shot("missing-${test.methodName}")
                error("The car never showed it")
            }
            SystemClock.sleep(100)
        }
    }
}
