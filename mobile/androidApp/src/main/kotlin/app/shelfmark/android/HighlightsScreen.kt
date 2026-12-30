package app.shelfmark.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Marking
import app.shelfmark.library.matching
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HighlightsScreen(
    catalog: Catalog,
    library: Library,
    onChoose: (Long) -> Unit,
    onOpen: (OpenBook) -> Unit,
    onBack: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val all by catalog.highlights.collectAsState()
    var search by rememberSaveable { mutableStateOf("") }
    var editing by remember { mutableStateOf<String?>(null) }
    val shown = remember(all, search) { all.matching(search) }
    val open = opening(library, onOpen)
    val background = MaterialTheme.colorScheme.background

    Scaffold(
        topBar = {
            TopAppBar(
                title = { SearchField(search, stringResource(R.string.search_highlights)) { search = it } },
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        bottomBar = bar,
    ) { padding ->
        LazyColumn(
            Modifier.padding(top = padding.calculateTopPadding()).imePadding().fillMaxSize(),
            contentPadding = PaddingValues(top = 8.dp, bottom = 16.dp + padding.calculateBottomPadding()),
        ) {
            shown.forEach { (entry, marks) ->
                item(entry.id) { Source(entry) { onChoose(entry.id) } }
                items(marks, { it.id }) { MarkRow(it, { null }, { open(entry, it) }, { editing = it.id }) }
            }
            if (shown.isEmpty()) {
                item { Remark(stringResource(if (all.isEmpty()) R.string.no_highlights else R.string.nothing_found)) }
            }
        }
    }
    all.forEach { (entry, marks) ->
        marks.find { it.id == editing }?.let { mark -> MarkSheet(catalog, entry, mark, onDismiss = { editing = null }) }
    }
}

@Composable
fun Remembered(
    mark: Marking,
    entry: Entry,
    onOpen: () -> Unit,
    onAll: () -> Unit,
) = Panel(onOpen, PaddingValues(start = 16.dp, top = 4.dp, end = 4.dp, bottom = 16.dp)) {
    val all = stringResource(R.string.see_all_of, stringResource(R.string.marks))
    Row(verticalAlignment = Alignment.CenterVertically) {
        Muted(stringResource(R.string.highlight_of_the_day), Modifier.weight(1f))
        TextButton(onAll, Modifier.semantics { contentDescription = all }) { Text(stringResource(R.string.see_all)) }
    }
    Column(Modifier.padding(end = 12.dp), Arrangement.spacedBy(10.dp)) {
        Quoted(mark, lines = 6)
        mark.note?.let { Text(it, maxLines = 3, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium) }
        Muted((listOf(entry.title) + entry.authors).joinToString())
    }
}

@Composable
fun opening(
    library: Library,
    onOpen: (OpenBook) -> Unit,
): (Entry, Marking) -> Unit {
    val scope = rememberCoroutineScope()
    var opens by remember { mutableStateOf(false) }
    return { entry, mark ->
        if (!opens) {
            opens = true
            scope.launch {
                library.open(entry, mark.quote)?.let(onOpen)
                opens = false
            }
        }
    }
}

@Composable
private fun Source(
    entry: Entry,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(MARGIN, 10.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Cover(entry, Modifier.width(36.dp), titled = false)
        Column(Modifier.weight(1f)) {
            Text(entry.title, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
            Muted(entry.byline)
        }
    }
}
