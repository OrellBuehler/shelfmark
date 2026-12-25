package app.shelfmark.android

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Fact
import app.shelfmark.library.Saved
import kotlinx.coroutines.launch

@Composable
fun DownloadsScreen(
    catalog: Catalog,
    onBack: () -> Unit,
) {
    val offline by catalog.offline.collectAsState()
    val saved by catalog.saved.collectAsState()
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var clears by remember { mutableStateOf(false) }

    SettingsPage(stringResource(R.string.downloads), remember { SnackbarHostState() }, onBack) {
        item {
            Block {
                Setting(
                    stringResource(R.string.keep_ready),
                    stringResource(R.string.keep_ready_hint),
                    offline.on,
                    catalog::setOffline,
                )
            }
        }
        item {
            Block {
                val size = Formatter.formatShortFileSize(context, saved.sumOf { it.size })
                Heading(if (saved.isEmpty()) stringResource(R.string.no_downloads) else stringResource(R.string.downloads_size, size))
                if (saved.isNotEmpty()) {
                    TextButton({ clears = true }) { Text(stringResource(R.string.remove_all), color = MaterialTheme.colorScheme.error) }
                }
            }
        }
        items(saved, { it.id }) { SavedRow(it) { scope.launch { catalog.remove(it) } } }
    }
    if (clears) {
        Confirm(
            Fact(stringResource(R.string.remove_all), stringResource(R.string.remove_all_hint)),
            stringResource(R.string.remove),
            onConfirm = { scope.launch { catalog.removeDownloads() } },
            onDismiss = { clears = false },
        )
    }
}

@Composable
private fun SavedRow(
    saved: Saved,
    onRemove: () -> Unit,
) = Block {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Cover(saved.entry, Modifier.width(36.dp), titled = false)
        Column(Modifier.weight(1f)) {
            Text(saved.entry.title, overflow = TextOverflow.Ellipsis, maxLines = 1)
            val size = Formatter.formatShortFileSize(LocalContext.current, saved.size)
            Muted(if (saved.listens) stringResource(R.string.audiobook) + " · " + size else size)
        }
        IconButton(onRemove) {
            Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.remove_download_of, saved.entry.title))
        }
    }
}
