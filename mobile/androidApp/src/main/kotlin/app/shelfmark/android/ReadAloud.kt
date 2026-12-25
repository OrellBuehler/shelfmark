package app.shelfmark.android

import app.shelfmark.epub.Narrator
import app.shelfmark.epub.PagesView
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow

enum class Speech { Off, Paused, Playing }

class ReadAloud(
    view: PagesView,
) {
    private val narrator = Narrator(view)
    private val now = MutableStateFlow(Speech.Off)
    private val broken = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    val speech: StateFlow<Speech> = now.asStateFlow()
    val failures: Flow<Unit> = broken.asSharedFlow()
    var speed by narrator::speed

    init {
        narrator.onChange = { part, plays ->
            now.value =
                when {
                    plays -> Speech.Playing
                    part != null -> Speech.Paused
                    else -> Speech.Off
                }
        }
        narrator.onError = {
            broken.tryEmit(Unit)
            stop()
        }
    }

    fun play() = narrator.play()

    fun pause() = narrator.pause()

    fun next() = narrator.next()

    fun previous() = narrator.previous()

    fun stop() = narrator.stop()

    fun close() {
        narrator.pause()
        now.value = Speech.Off
    }
}
