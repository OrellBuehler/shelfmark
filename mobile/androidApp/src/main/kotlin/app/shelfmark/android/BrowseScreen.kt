package app.shelfmark.android

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Kind
import app.shelfmark.library.Pick

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BrowseScreen(
    catalog: Catalog,
    onPick: (Pick) -> Unit,
    onBack: () -> Unit,
) {
    val all by catalog.choices.collectAsState()
    var kind by remember { mutableStateOf(Kind.Authors) }
    var search by remember { mutableStateOf("") }
    val found = remember(all, kind, search) { catalog.find(kind, search) }
    val background = MaterialTheme.colorScheme.background

    Scaffold(
        topBar = {
            Column {
                TopAppBar(
                    title = { SearchField(search, stringResource(R.string.search)) { search = it } },
                    navigationIcon = {
                        IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
                    },
                    colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
                )
                PrimaryScrollableTabRow(kind.ordinal, containerColor = background, edgePadding = 0.dp) {
                    Kind.entries.forEach { Tab(it == kind, onClick = { kind = it }, text = { Text(stringResource(it.label)) }) }
                }
            }
        },
    ) { padding ->
        key(kind) {
            LazyColumn(Modifier.padding(padding).imePadding().fillMaxSize()) {
                items(found, { it.pick.name }) { choice ->
                    ListItem(
                        onClick = { onPick(choice.pick) },
                        trailingContent = choice.count?.let { { Text("$it") } },
                        colors = ListItemDefaults.colors(containerColor = background),
                    ) { Text(choice.pick.name) }
                }
                if (found.isEmpty()) {
                    item {
                        Text(
                            stringResource(R.string.nothing_found),
                            Modifier.padding(vertical = 48.dp).fillMaxWidth(),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
            }
        }
    }
}

private val Kind.label
    get() =
        when (this) {
            Kind.Authors -> R.string.authors
            Kind.Series -> R.string.order_series
            Kind.Tags -> R.string.tags
            Kind.Status -> R.string.status
            Kind.Saved -> R.string.saved
        }
