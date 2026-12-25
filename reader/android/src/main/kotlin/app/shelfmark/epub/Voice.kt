package app.shelfmark.epub

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import java.util.Locale

private const val GOOGLE = "com.google.android.tts"

internal class Piece(
    val start: Int,
    val end: Int,
)

internal fun pieces(
    text: String,
    from: Int,
    limit: Int,
): List<Piece> {
    val found = mutableListOf<Piece>()
    var start = from
    while (start < text.length) {
        val most = start + limit
        val end = if (most >= text.length) text.length else text.lastIndexOf(' ', most - 1).takeIf { it > start }?.plus(1) ?: most
        found += Piece(start, end)
        start = end
    }
    return found
}

internal fun markup(
    text: String,
    sounds: List<Sound>,
    piece: Piece,
): String {
    val escape = { part: String ->
        part
            .replace("&", "&amp;")
            .replace("<", "&lt;")
            .replace(">", "&gt;")
            .replace("\"", "&quot;")
    }
    val out = StringBuilder("<speak>")
    var at = piece.start
    for (sound in sounds.filter { it.start.toInt() >= piece.start && it.end.toInt() <= piece.end }) {
        val (start, end) = sound.start.toInt() to sound.end.toInt()
        out.append(escape(text.substring(at, start)))
        out.append("<phoneme alphabet=\"ipa\" ph=\"${escape(sound.ipa)}\">${escape(text.substring(start, end))}</phoneme>")
        at = end
    }
    return out.append(escape(text.substring(at, piece.end))).append("</speak>").toString()
}

internal class Voice(
    context: Context,
    private val onEnd: () -> Unit,
    private val onFail: () -> Unit,
) {
    var at = 0
        private set

    private val main = Handler(Looper.getMainLooper())
    private var works: Boolean? = null
    private var waiting: (() -> Unit)? = null
    private var turn = 0
    private val engine: TextToSpeech = TextToSpeech(context.applicationContext) { status -> main.post { start(status) } }

    private fun start(status: Int) {
        works = status == TextToSpeech.SUCCESS
        engine.setOnUtteranceProgressListener(
            object : UtteranceProgressListener() {
                override fun onStart(id: String) = Unit

                override fun onRangeStart(
                    id: String,
                    start: Int,
                    end: Int,
                    frame: Int,
                ) = heard(id) { offset, _ -> if (offset >= 0) at = offset + start }

                override fun onDone(id: String) = heard(id) { _, isLast -> if (isLast) onEnd() }

                @Deprecated("Deprecated in Java")
                override fun onError(id: String) = heard(id) { _, _ -> onFail() }
            },
        )
        waiting?.invoke()
        waiting = null
    }

    private fun heard(
        id: String,
        action: (Int, Boolean) -> Unit,
    ) {
        main.post {
            val (turn, offset, isLast) = id.split(' ')
            if (turn.toInt() == this.turn) action(offset.toInt(), isLast.toBoolean())
        }
    }

    fun say(
        part: Part,
        from: Int,
        speed: Float,
    ) {
        stop()
        at = from
        if (works == null) {
            waiting = { say(part, from, speed) }
            return
        }
        if (works == false || !choose(part.language)) return onFail()
        engine.setSpeechRate(speed)
        val hasSounds = part.sounds.isNotEmpty() && engine.defaultEngine == GOOGLE
        val limit = TextToSpeech.getMaxSpeechInputLength() / if (hasSounds) 4 else 1
        val pieces = pieces(part.text, from, limit)
        for (piece in pieces) {
            val text = if (hasSounds) markup(part.text, part.sounds, piece) else part.text.substring(piece.start, piece.end)
            val offset = if (hasSounds) -1 else piece.start
            val how = if (piece === pieces.first()) TextToSpeech.QUEUE_FLUSH else TextToSpeech.QUEUE_ADD
            if (engine.speak(text, how, null, "$turn $offset ${piece === pieces.last()}") != TextToSpeech.SUCCESS) return onFail()
        }
        if (pieces.isEmpty()) main.post(onEnd)
    }

    private fun choose(language: String?): Boolean {
        val wanted = language?.let(Locale::forLanguageTag)
        return listOfNotNull(wanted, Locale.getDefault(), Locale.US).any { engine.setLanguage(it) >= TextToSpeech.LANG_AVAILABLE }
    }

    fun stop() {
        turn++
        waiting = null
        engine.stop()
    }

    fun close() {
        stop()
        engine.shutdown()
    }
}
