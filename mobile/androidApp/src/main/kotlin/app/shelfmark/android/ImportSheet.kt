package app.shelfmark.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Import
import app.shelfmark.library.summary

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ImportSheet(
    imports: List<Import>,
    onChoose: (Long) -> Unit,
    onDismiss: () -> Unit,
) = ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
    LazyColumn(contentPadding = PaddingValues(24.dp, 0.dp, 24.dp, 24.dp)) {
        item { Text(summary(imports), Modifier.padding(bottom = 8.dp), style = MaterialTheme.typography.titleLarge) }
        items(imports) { import ->
            val book = import.book
            Row(
                Modifier.clickable(book != null) { book?.let(onChoose) }.fillMaxWidth().padding(vertical = 10.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(import.name, overflow = TextOverflow.Ellipsis, maxLines = 2)
                    import.problem?.let {
                        Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                    }
                }
                when {
                    book != null -> Icon(painterResource(R.drawable.ic_check), stringResource(R.string.added))
                    import.progress >= 1f && !import.isDone -> CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                    !import.isDone -> CircularProgressIndicator({ import.progress }, Modifier.size(20.dp), strokeWidth = 2.dp)
                }
            }
        }
    }
}
