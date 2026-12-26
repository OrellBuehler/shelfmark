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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Choice
import app.shelfmark.library.Kind
import app.shelfmark.library.Pick

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BrowseScreen(
    catalog: Catalog,
    first: Kind,
    onPick: (Pick) -> Unit,
    onBack: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val all by catalog.choices.collectAsState()
    val kinds = Kind.entries.filter { kind -> kind == first || kind != Kind.Status && all.any { it.pick.kind == kind } }
    var kind by rememberSaveable { mutableStateOf(first) }
    var search by rememberSaveable { mutableStateOf("") }
    val found = remember(all, kind, search) { catalog.find(kind, search) }
    val background = MaterialTheme.colorScheme.background

    Scaffold(
        topBar = {
            Column {
                TopAppBar(
                    title = { SearchField(search, stringResource(R.string.search)) { search = it } },
                    navigationIcon = {
                        IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                    },
                    colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
                )
                PrimaryTabRow(kinds.indexOf(kind), containerColor = background) {
                    kinds.forEach { Tab(it == kind, onClick = { kind = it }, text = { Short(stringResource(it.label)) }) }
                }
            }
        },
        bottomBar = bar,
    ) { padding ->
        key(kind) {
            LazyColumn(
                Modifier.padding(top = padding.calculateTopPadding()).imePadding().fillMaxSize(),
                contentPadding = PaddingValues(top = 8.dp, bottom = 8.dp + padding.calculateBottomPadding()),
            ) {
                items(found, { it.pick.name }) { choice -> ChoiceLine(choice) { onPick(choice.pick) } }
                if (found.isEmpty()) item { Remark(stringResource(R.string.nothing_found)) }
            }
        }
    }
}

@Composable
private fun ChoiceLine(
    choice: Choice,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(MARGIN, 8.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        if (choice.books.isEmpty()) {
            Icon(painterResource(choice.pick.kind.icon), null, Modifier.size(24.dp), MaterialTheme.colorScheme.primary)
        } else {
            Stack(choice.books)
        }
        Column(Modifier.weight(1f)) {
            Text(choice.pick.name, overflow = TextOverflow.Ellipsis, maxLines = 2, style = MaterialTheme.typography.titleSmall)
            if (choice.text.isNotEmpty()) Muted(choice.text)
        }
        Icon(painterResource(R.drawable.ic_next), null, Modifier.size(20.dp), MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

val Kind.label
    get() =
        when (this) {
            Kind.Authors -> R.string.authors
            Kind.Series -> R.string.order_series
            Kind.Tags -> R.string.tags
            Kind.Status -> R.string.status
            Kind.Saved -> R.string.saved
        }

val Kind.icon
    get() =
        when (this) {
            Kind.Authors -> R.drawable.ic_person
            Kind.Series -> R.drawable.ic_series
            Kind.Tags -> R.drawable.ic_tag
            Kind.Status -> R.drawable.ic_check
            Kind.Saved -> R.drawable.ic_bookmark
        }
