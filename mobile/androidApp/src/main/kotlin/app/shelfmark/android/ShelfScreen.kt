package app.shelfmark.android

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.shelfmark.reader.Book
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShelfScreen(
    library: Library,
    onOpen: (OpenBook) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val cannotOpen = stringResource(R.string.cannot_open)
    var books by remember { mutableStateOf<List<Book>?>(null) }
    val picker =
        rememberLauncherForActivityResult(OpenDocument()) { uri ->
            if (uri != null) {
                scope.launch {
                    library.add(uri)
                    books = library.books()
                }
            }
        }
    LaunchedEffect(library) { books = library.books() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.app_name)) },
                actions = {
                    TextButton(onClick = { picker.launch(arrayOf("application/epub+zip", "application/octet-stream")) }) {
                        Text(stringResource(R.string.add_book))
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        if (books?.isEmpty() == true) {
            Text(stringResource(R.string.empty), Modifier.padding(padding).padding(16.dp))
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            items(books.orEmpty(), key = { it.path }) { book ->
                BookRow(book, remember(book) { library.shelf.place(book)?.totalProgression }) {
                    scope.launch {
                        val open = library.open(book)
                        if (open == null) snackbar.showSnackbar(cannotOpen) else onOpen(open)
                    }
                }
                HorizontalDivider()
            }
        }
    }
}

@Composable
private fun BookRow(
    book: Book,
    progress: Double?,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(book.title, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
        if (progress != null) {
            Text(
                stringResource(R.string.percent, (progress * 100).roundToInt()),
                Modifier.padding(start = 16.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
