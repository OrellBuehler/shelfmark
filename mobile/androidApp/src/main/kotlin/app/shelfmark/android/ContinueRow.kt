package app.shelfmark.android

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Started
import kotlinx.coroutines.launch

@Composable
fun ContinueRow(
    catalog: Catalog,
    library: Library,
    edge: Dp,
    onOpen: (OpenBook) -> Unit,
) {
    val started by catalog.started.collectAsState()
    val downloads by catalog.downloads.collectAsState()
    val scope = rememberCoroutineScope()
    var opens by remember { mutableStateOf(false) }
    if (started.isEmpty()) return

    val open = { book: Started ->
        if (book.listens) {
            library.listen(book.entry)
        } else {
            opens = true
            scope.launch {
                library.open(book.entry)?.let(onOpen)
                opens = false
            }
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.resume), style = MaterialTheme.typography.titleMedium)
        LazyRow(
            Modifier.layout { row, room ->
                val side = edge.roundToPx()
                val placed = row.measure(room.copy(maxWidth = room.maxWidth + 2 * side))
                layout(room.maxWidth, placed.height) { placed.place(-side, 0) }
            },
            contentPadding = PaddingValues(horizontal = edge),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(started, { it.entry.id }) { book ->
                ContinueCard(book, downloads[book.entry.id], !opens, Modifier.animateItem()) { open(book) }
            }
        }
    }
}

@Composable
private fun ContinueCard(
    book: Started,
    download: Float?,
    enabled: Boolean,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Surface(onClick, modifier.width(256.dp), enabled, RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surface) {
        Row(
            Modifier.clearAndSetSemantics { contentDescription = book.label }.padding(10.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            Box {
                Cover(book.entry, Modifier.width(52.dp), titled = false)
                if (download != null) Box(Modifier.align(Alignment.BottomEnd).padding(4.dp)) { Badge(book.entry, download) }
            }
            Column(Modifier.weight(1f)) {
                Text(book.entry.title, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
                Text(
                    book.entry.byline,
                    color = muted,
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 1,
                    style = MaterialTheme.typography.bodySmall,
                )
                LinearProgressIndicator({ book.fraction.toFloat() }, Modifier.padding(top = 10.dp, bottom = 4.dp).fillMaxWidth())
                Text(book.text, color = muted, style = MaterialTheme.typography.labelSmall)
            }
        }
    }
}
