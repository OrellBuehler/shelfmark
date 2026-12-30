package app.shelfmark.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.shelfmark.library.Entry
import app.shelfmark.library.duration

val MARGIN = 16.dp
val COVERS = GridCells.Adaptive(98.dp)

fun LazyGridScope.wide(content: @Composable () -> Unit) = item(span = { GridItemSpan(maxLineSpan) }) { content() }

@Composable
fun Title(
    text: String,
    modifier: Modifier = Modifier,
    hint: String? = null,
) {
    Column(modifier) {
        Text(text, Modifier.semantics { heading() }, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)
        if (hint != null) Muted(hint)
    }
}

@Composable
fun Short(
    text: String,
    style: TextStyle = LocalTextStyle.current,
) = Text(text, autoSize = TextAutoSize.StepBased(8.sp, style.fontSize), maxLines = 1, softWrap = false, style = style)

@Composable
fun Panel(
    onClick: (() -> Unit)? = null,
    padding: PaddingValues = PaddingValues(16.dp),
    content: @Composable () -> Unit,
) = Surface(Modifier.fillMaxWidth(), RoundedCornerShape(20.dp), MaterialTheme.colorScheme.surface) {
    Box(if (onClick == null) Modifier.padding(padding) else Modifier.clickable(onClick = onClick).padding(padding), Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 520.dp).fillMaxWidth()) { content() }
    }
}

@Composable
fun <T> Segments(
    all: List<T>,
    chosen: T?,
    label: @Composable (T) -> String,
    modifier: Modifier = Modifier,
    onChoose: (T) -> Unit,
) = SingleChoiceSegmentedButtonRow(modifier.widthIn(max = 520.dp).fillMaxWidth()) {
    all.forEachIndexed { index, one ->
        SegmentedButton(
            selected = one == chosen,
            onClick = { onChoose(one) },
            shape = SegmentedButtonDefaults.itemShape(index, all.size),
            contentPadding = PaddingValues(horizontal = 6.dp),
            icon = {},
        ) { Short(label(one), MaterialTheme.typography.bodyMedium) }
    }
}

@Composable
fun Strip(
    title: String,
    onAll: (() -> Unit)? = null,
    hint: String? = null,
    content: LazyListScope.() -> Unit,
) {
    Column {
        Row(Modifier.fillMaxWidth().padding(start = MARGIN, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Title(title, Modifier.weight(1f).padding(vertical = 10.dp), hint)
            if (onAll != null) {
                val label = stringResource(R.string.see_all_of, title)
                TextButton(onAll, Modifier.semantics { contentDescription = label }) { Text(stringResource(R.string.see_all)) }
            }
        }
        LazyRow(
            Modifier.fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = MARGIN),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            content = content,
        )
    }
}

fun LazyListScope.books(
    entries: List<Entry>,
    downloads: Map<Long, Float>,
    onChoose: (Long) -> Unit,
    numbered: Boolean = false,
) = items(entries, { it.id }) { entry ->
    BookCell(entry, downloads[entry.id], Modifier.animateItem().width(112.dp), numbered) { onChoose(entry.id) }
}

fun LazyGridScope.books(
    entries: List<Entry>,
    downloads: Map<Long, Float>,
    asList: Boolean,
    numbered: Boolean = false,
    onChoose: (Long) -> Unit,
) = items(entries, { it.id }, { if (asList) GridItemSpan(maxLineSpan) else GridItemSpan(1) }) { entry ->
    if (asList) {
        BookLine(entry, downloads[entry.id], Modifier.animateItem()) { onChoose(entry.id) }
    } else {
        BookCell(entry, downloads[entry.id], Modifier.animateItem(), numbered) { onChoose(entry.id) }
    }
}

@Composable
fun BookCell(
    entry: Entry,
    progress: Float?,
    modifier: Modifier,
    numbered: Boolean = false,
    onClick: () -> Unit,
) {
    Column(modifier.clickable(onClick = onClick), Arrangement.spacedBy(2.dp)) {
        Box(Modifier.padding(bottom = 4.dp)) {
            Cover(entry)
            Signs(entry, progress, Modifier.align(Alignment.BottomEnd).padding(6.dp))
        }
        Text(entry.title, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
        Line(entry.place?.takeIf { numbered } ?: entry.byline)
    }
}

@Composable
private fun Line(text: String) =
    Text(
        text,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        overflow = TextOverflow.Ellipsis,
        maxLines = 1,
        style = MaterialTheme.typography.bodySmall,
    )

@Composable
fun BookLine(
    entry: Entry,
    progress: Float?,
    modifier: Modifier = Modifier,
    inset: PaddingValues = PaddingValues(),
    onClick: () -> Unit,
) {
    Row(
        modifier.fillMaxWidth().clickable(onClick = onClick).padding(inset),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Cover(entry, Modifier.width(48.dp), titled = false)
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Text(entry.title, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
            Line(entry.byline)
            val time = entry.audio?.takeIf { entry.playable }?.let { duration(it.durationMs / 1000) }
            val facts = listOfNotNull(entry.place, time, entry.state?.label).joinToString(" · ")
            if (facts.isNotEmpty()) Line(facts)
        }
        Signs(entry, progress)
    }
}

@Composable
private fun Signs(
    entry: Entry,
    progress: Float?,
    modifier: Modifier = Modifier,
) = Row(modifier, Arrangement.spacedBy(4.dp)) {
    if (entry.playable) {
        val spot = Modifier.size(24.dp).background(Color.Black.copy(alpha = 0.55f), CircleShape)
        Icon(painterResource(R.drawable.ic_audio), stringResource(R.string.audiobook), spot.padding(5.dp), Color.White)
    }
    Badge(entry, progress)
}

@Composable
fun Badge(
    entry: Entry,
    progress: Float?,
) {
    if (progress == null && entry.file == null && !(entry.isAudiobook && entry.audioSaved)) return
    Box(Modifier.size(24.dp).background(MaterialTheme.colorScheme.primary, CircleShape), Alignment.Center) {
        if (progress != null) {
            CircularProgressIndicator({ progress }, Modifier.size(16.dp), MaterialTheme.colorScheme.onPrimary, 2.dp)
        } else {
            Icon(
                painterResource(R.drawable.ic_download),
                stringResource(R.string.downloaded),
                Modifier.size(15.dp),
                MaterialTheme.colorScheme.onPrimary,
            )
        }
    }
}

@Composable
fun Stack(
    books: List<Entry>,
    modifier: Modifier = Modifier,
) {
    val edge = Modifier.border(1.5.dp, MaterialTheme.colorScheme.background, RoundedCornerShape(8.dp))
    Box(modifier.width(72.dp)) {
        books.withIndex().reversed().forEach { (index, entry) ->
            Cover(entry, Modifier.padding(start = 14.dp * index).width(44.dp).then(edge), titled = false)
        }
    }
}
