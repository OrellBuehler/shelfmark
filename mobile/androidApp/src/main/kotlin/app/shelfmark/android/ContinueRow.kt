package app.shelfmark.android

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Started
import kotlinx.coroutines.launch

@Composable
fun ContinueRow(
    catalog: Catalog,
    library: Library,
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

    Strip(stringResource(R.string.resume)) {
        items(started, { it.entry.id }) { book ->
            val left = remember(book) { if (book.listens) null else catalog.timeLeft(book.entry.id) }
            ContinueCard(book, left, downloads[book.entry.id], !opens, Modifier.animateItem()) { open(book) }
        }
    }
}

@Composable
private fun ContinueCard(
    book: Started,
    left: String?,
    download: Float?,
    enabled: Boolean,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Surface(onClick, modifier.width(300.dp), enabled, RoundedCornerShape(20.dp), MaterialTheme.colorScheme.surface) {
        Row(
            Modifier.clearAndSetSemantics { contentDescription = book.label }.padding(12.dp),
            Arrangement.spacedBy(14.dp),
            Alignment.CenterVertically,
        ) {
            Box {
                Cover(book.entry, Modifier.width(76.dp), titled = false)
                if (download != null) Box(Modifier.align(Alignment.BottomEnd).padding(4.dp)) { Badge(book.entry, download) }
            }
            Column(Modifier.weight(1f)) {
                Text(book.entry.title, overflow = TextOverflow.Ellipsis, maxLines = 2, style = MaterialTheme.typography.titleSmall)
                Text(
                    book.entry.byline,
                    color = muted,
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 1,
                    style = MaterialTheme.typography.bodySmall,
                )
                LinearProgressIndicator({ book.fraction.toFloat() }, Modifier.padding(top = 12.dp, bottom = 6.dp).fillMaxWidth())
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Icon(painterResource(if (book.listens) R.drawable.ic_audio else R.drawable.ic_book), null, Modifier.size(14.dp), muted)
                    Text(
                        listOfNotNull(book.text, left).joinToString(" · "),
                        color = muted,
                        overflow = TextOverflow.Ellipsis,
                        maxLines = 1,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
    }
}
