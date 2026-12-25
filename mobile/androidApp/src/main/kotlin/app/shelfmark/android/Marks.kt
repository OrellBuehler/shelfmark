package app.shelfmark.android

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.LabeledIntent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Ink
import app.shelfmark.library.Marking
import app.shelfmark.library.signed
import app.shelfmark.library.toMarkdown
import app.shelfmark.library.wikipedia
import kotlinx.coroutines.launch

fun Context.share(text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    startActivity(Intent.createChooser(send, null))
}

private fun Context.lookUp(
    text: String,
    languages: List<String>,
) {
    val send =
        Intent(Intent.ACTION_PROCESS_TEXT)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_PROCESS_TEXT, text)
            .putExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, true)
    val article = Intent(Intent.ACTION_VIEW, wikipedia(text, languages).toUri())
    val more = arrayOf(LabeledIntent(article, packageName, R.string.wikipedia, 0))
    startActivity(Intent.createChooser(send, getString(R.string.look_up)).putExtra(Intent.EXTRA_INITIAL_INTENTS, more))
}

private val Ink.label
    get() =
        when (this) {
            Ink.Yellow -> R.string.yellow
            Ink.Green -> R.string.green
            Ink.Blue -> R.string.blue
            Ink.Pink -> R.string.pink
            Ink.Purple -> R.string.purple
        }

@Composable
private fun Inks(
    chosen: Ink?,
    onChoose: (Ink) -> Unit,
) {
    Row {
        Ink.entries.forEach { ink ->
            val label = stringResource(ink.label)
            Box(
                Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .clickable { onChoose(ink) }
                    .semantics {
                        contentDescription = label
                        selected = ink == chosen
                    },
                Alignment.Center,
            ) {
                Box(Modifier.size(30.dp).background(Color(ink.color), CircleShape), Alignment.Center) {
                    if (ink == chosen) Icon(painterResource(R.drawable.ic_check), null, Modifier.size(20.dp), Color.Black)
                }
            }
        }
    }
}

@Composable
fun SelectionBar(
    selected: Selected,
    entry: Entry?,
    onInk: (Ink) -> Unit,
    onNote: () -> Unit,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val text = selected.quote.text
    Surface(modifier, RoundedCornerShape(16.dp), shadowElevation = 6.dp) {
        Column(Modifier.padding(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Inks(null, onInk)
            Row {
                TextButton(onNote) { Text(stringResource(R.string.note)) }
                TextButton({
                    scope.launch {
                        clipboard.setClipEntry(ClipData.newPlainText(null, text).toClipEntry())
                        onDone()
                    }
                }) { Text(stringResource(R.string.copy)) }
                TextButton({
                    context.share(signed(text, entry?.title.orEmpty(), entry?.authors.orEmpty()))
                    onDone()
                }) { Text(stringResource(R.string.share)) }
                TextButton({ context.lookUp(text, entry?.languages.orEmpty()) }) { Text(stringResource(R.string.look_up)) }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MarkSheet(
    catalog: Catalog,
    entry: Entry?,
    mark: Marking,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    var note by remember { mutableStateOf(mark.note.orEmpty()) }
    val latest by rememberUpdatedState(mark)
    val written by rememberUpdatedState(note)
    var removed by remember { mutableStateOf(false) }
    DisposableEffect(Unit) {
        onDispose { if (!removed && written.trim() != latest.note.orEmpty()) catalog.change(latest.copy(note = written)) }
    }
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        Column(
            Modifier
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
                .padding(bottom = 16.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            if (mark.text.isNotBlank()) Quoted(mark, lines = 6)
            mark.ink?.let { Inks(it) { ink -> catalog.change(latest.copy(ink = ink, note = written)) } }
            OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.note)) }, minLines = 2)
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                TextButton({
                    removed = true
                    catalog.remove(mark)
                    onDismiss()
                }) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
                if (mark.text.isNotBlank()) {
                    TextButton({ context.share(signed(mark.text, entry?.title.orEmpty(), entry?.authors.orEmpty())) }) {
                        Text(stringResource(R.string.share))
                    }
                }
                TextButton(onDismiss) { Text(stringResource(R.string.done)) }
            }
        }
    }
}

@Composable
private fun Quoted(
    mark: Marking,
    lines: Int,
) {
    Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(12.dp)) {
        mark.ink?.let { Box(Modifier.width(4.dp).fillMaxHeight().background(Color(it.color), CircleShape)) }
        Text(mark.text.trim(), fontFamily = FontFamily.Serif, maxLines = lines, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
fun MarksList(
    marks: List<Marking>,
    entry: Entry?,
    pageAt: (Double) -> Int?,
    onOpen: (Marking) -> Unit,
    onEdit: ((Marking) -> Unit)? = null,
) {
    val context = LocalContext.current
    if (marks.isEmpty()) {
        Text(stringResource(R.string.no_marks), Modifier.padding(32.dp), MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    LazyColumn {
        if (marks.any { !it.isBookmark || it.note != null }) {
            item {
                TextButton(
                    { context.share(marks.toMarkdown(entry?.title.orEmpty(), entry?.authors.orEmpty())) },
                    Modifier.padding(horizontal = 4.dp),
                ) { Text(stringResource(R.string.export)) }
            }
        }
        items(marks, { it.id }) { MarkRow(it, pageAt, { onOpen(it) }, onEdit?.let { edit -> { edit(it) } }) }
    }
}

@Composable
private fun MarkRow(
    mark: Marking,
    pageAt: (Double) -> Int?,
    onOpen: () -> Unit,
    onEdit: (() -> Unit)?,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val small = MaterialTheme.typography.bodySmall
    val at = mark.place?.totalProgression
    Row(Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(start = 16.dp, top = 10.dp, bottom = 10.dp)) {
        Column(Modifier.weight(1f).padding(end = 16.dp), Arrangement.spacedBy(4.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                if (mark.isBookmark) {
                    Icon(painterResource(R.drawable.ic_bookmarked), stringResource(R.string.bookmark), Modifier.size(16.dp), muted)
                }
                Text(mark.chapter.orEmpty(), Modifier.weight(1f), muted, maxLines = 1, overflow = TextOverflow.Ellipsis, style = small)
                if (at != null) Text(pageAt(at)?.toString() ?: percent(at), color = muted, style = small)
            }
            if (mark.text.isNotBlank()) Quoted(mark, lines = 3)
            mark.note?.let { Text(it, maxLines = 3, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium) }
        }
        if (onEdit != null) IconButton(onEdit) { Icon(painterResource(R.drawable.ic_note), stringResource(R.string.edit), tint = muted) }
    }
}
