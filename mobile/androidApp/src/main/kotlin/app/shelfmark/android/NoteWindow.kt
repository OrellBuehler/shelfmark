package app.shelfmark.android

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.shelfmark.epub.EpubReader
import app.shelfmark.epub.Hit
import app.shelfmark.epub.Page
import app.shelfmark.epub.Screen
import app.shelfmark.reader.Look

private const val HIGHEST = 0.6f

class DrawnNote(
    val reader: EpubReader?,
    val strips: List<Pair<Page, ImageBitmap>>,
) {
    fun hit(
        x: Float,
        y: Float,
    ): Hit? {
        var top = 0
        for ((page, picture) in strips) {
            if (y < top + picture.height) return reader?.hit(page, x, y - top)
            top += picture.height
        }
        return null
    }
}

@Composable
fun NoteWindow(
    engine: RustEngine,
    note: Hit.Note,
    look: Look,
    onHit: (Hit?) -> Unit,
    onPage: (Page) -> Unit,
    onDismiss: () -> Unit,
) {
    val edges = pageEdges()
    val paper = Color(look.paper.background)
    val line = Color(look.paper.ink).copy(alpha = 0.2f)
    BoxWithConstraints(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { onDismiss() } }) {
        val density = LocalDensity.current
        val at = with(density) { engine.tapped.y.toDp() }
        val isLow = at > maxHeight / 2
        val width = minOf(maxWidth - 32.dp, 520.dp)
        val screen =
            with(density) { Screen(width.roundToPx().toUInt(), (maxHeight * HIGHEST).roundToPx().toUInt(), density.density) }
        val style =
            look
                .toStyle(PaddingValues())
                .copy(justify = false, marginTop = 14f, marginRight = 18f, marginBottom = 14f, marginLeft = 18f)
        val drawn by produceState<DrawnNote?>(null, note, screen, style) { value = engine.draw(note, screen, style) }
        val shown = drawn ?: return@BoxWithConstraints
        DisposableEffect(shown) { onDispose { shown.reader?.close() } }
        val gap = 20.dp
        val room = if (isLow) at - gap - edges.calculateTopPadding() else maxHeight - at - gap - edges.calculateBottomPadding()
        val place = if (isLow) Modifier.padding(bottom = maxHeight - at + gap) else Modifier.padding(top = at + gap)
        val title = stringResource(R.string.note)
        Surface(
            place
                .align(if (isLow) Alignment.BottomCenter else Alignment.TopCenter)
                .width(width)
                .heightIn(max = minOf(room - 8.dp, maxHeight * HIGHEST))
                .semantics { paneTitle = title }
                .pointerInput(Unit) { detectTapGestures {} },
            RoundedCornerShape(16.dp),
            paper,
            Color(look.paper.ink),
            shadowElevation = 8.dp,
            border = BorderStroke(1.dp, line),
        ) {
            Column {
                Column(
                    Modifier
                        .weight(1f, false)
                        .verticalScroll(rememberScrollState())
                        .pointerInput(shown) { detectTapGestures { onHit(shown.hit(it.x, it.y)) } }
                        .semantics { contentDescription = note.text },
                ) {
                    shown.strips.forEach { (_, picture) ->
                        Image(picture, null, Modifier.fillMaxWidth(), contentScale = ContentScale.FillWidth)
                    }
                    if (shown.strips.isEmpty()) Text(note.text, Modifier.padding(18.dp, 14.dp))
                }
                note.page?.let { page ->
                    HorizontalDivider(color = line)
                    TextButton(
                        { onPage(page) },
                        Modifier.padding(horizontal = 6.dp),
                        colors = ButtonDefaults.textButtonColors(contentColor = Color(style.link.toLong() or 0xFF000000)),
                    ) { Text(stringResource(R.string.go_to_note)) }
                }
            }
        }
    }
}
