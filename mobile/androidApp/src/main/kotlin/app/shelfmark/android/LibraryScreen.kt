package app.shelfmark.android

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import app.shelfmark.library.Account
import app.shelfmark.library.Catalog
import app.shelfmark.library.Choice
import app.shelfmark.library.Filter
import app.shelfmark.library.Kind
import app.shelfmark.library.Order
import app.shelfmark.library.Pick
import app.shelfmark.library.Problem
import app.shelfmark.library.Scope
import app.shelfmark.library.Status
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryScreen(
    catalog: Catalog,
    onChoose: (Long) -> Unit,
    onPick: (Pick) -> Unit,
    onBrowse: (Kind) -> Unit,
    onInside: (String) -> Unit,
    onDiscover: (String) -> Unit,
    onSignIn: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val grid = rememberLazyGridState()
    val shown by catalog.shown.collectAsState()
    val filter by catalog.filter.collectAsState()
    val choices by catalog.choices.collectAsState()
    val downloads by catalog.downloads.collectAsState()
    val problem by catalog.problem.collectAsState()
    val account by catalog.account.collectAsState()
    val hasAudio by catalog.hasAudio.collectAsState()
    val asList by catalog.isList.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    val searches = filter.search.isNotBlank()
    val suggested = remember(choices, filter.search) { catalog.suggest(filter.search) }

    BackHandler(filter.narrows) { catalog.show(Filter(order = filter.order)) }
    LaunchedEffect(catalog) { snapshotFlow { filter }.drop(1).collect { grid.scrollToItem(0) } }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { SearchField(filter.search, stringResource(R.string.search)) { catalog.show(filter.copy(search = it)) } },
                actions = { LayoutButton(catalog, asList) },
                colors =
                    TopAppBarDefaults.topAppBarColors(
                        containerColor = MaterialTheme.colorScheme.background,
                        scrolledContainerColor = MaterialTheme.colorScheme.background,
                    ),
            )
        },
        bottomBar = bar,
    ) { padding ->
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                refreshing = true
                scope.launch {
                    catalog.refresh()
                    refreshing = false
                }
            },
            modifier = Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
        ) {
            LazyVerticalGrid(
                COVERS,
                Modifier.fillMaxSize(),
                grid,
                PaddingValues(MARGIN, 4.dp, MARGIN, 16.dp + padding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(if (asList) 14.dp else 20.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                wide {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Notice(problem, account, onSignIn)
                        if (searches) {
                            Suggestions(suggested, onPick, onInside = { onInside(filter.search) })
                        } else {
                            Doors(Kind.entries.filter { kind -> kind != Kind.Status && choices.any { it.pick.kind == kind } }, onBrowse)
                        }
                        if (hasAudio) Segments(Scope.entries, filter.scope, { it.label }) { catalog.show(filter.copy(scope = it)) }
                        Statuses(filter, catalog::show)
                        shown?.let { Sorting(it.size, filter, catalog::show) }
                    }
                }
                books(shown.orEmpty(), downloads, asList, onChoose = onChoose)
                if (shown == null && problem == null) wide { Loading() }
                if (shown?.isEmpty() == true && !refreshing) {
                    wide {
                        Column(Modifier.padding(vertical = 40.dp), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
                            Text(
                                stringResource(if (filter.narrows) R.string.no_matches else R.string.no_books),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            if (searches) {
                                FilledTonalButton({ onDiscover(filter.search) }) { Text(stringResource(R.string.search_stores)) }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun LayoutButton(
    catalog: Catalog,
    asList: Boolean,
) = IconButton({ catalog.showList(!asList) }) {
    Icon(
        painterResource(if (asList) R.drawable.ic_grid else R.drawable.ic_list),
        stringResource(if (asList) R.string.show_covers else R.string.show_list),
    )
}

@Composable
private fun Doors(
    kinds: List<Kind>,
    onBrowse: (Kind) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        kinds.forEach { kind ->
            Surface({ onBrowse(kind) }, Modifier.weight(1f), shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.padding(4.dp, 12.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
                    Icon(painterResource(kind.icon), null, Modifier.size(22.dp), MaterialTheme.colorScheme.primary)
                    Short(stringResource(kind.label), MaterialTheme.typography.labelMedium)
                }
            }
        }
    }
}

@Composable
private fun Suggestions(
    found: List<Choice>,
    onPick: (Pick) -> Unit,
    onInside: () -> Unit,
) {
    Suggestion(R.drawable.ic_search_text, null, stringResource(R.string.search_inside), onClick = onInside)
    found.forEach { choice ->
        val kind = choice.pick.kind
        Suggestion(kind.icon, stringResource(kind.label), choice.pick.name, choice.text) { onPick(choice.pick) }
    }
}

@Composable
private fun Suggestion(
    icon: Int,
    label: String?,
    text: String,
    hint: String? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 4.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Icon(painterResource(icon), label, tint = MaterialTheme.colorScheme.primary)
        Text(text, Modifier.weight(1f), overflow = TextOverflow.Ellipsis, maxLines = 1)
        if (hint != null) Muted(hint)
    }
}

@Composable
private fun Statuses(
    filter: Filter,
    onChange: (Filter) -> Unit,
) {
    LazyRow(
        Modifier.fillMaxWidth().layout { row, limits ->
            val margin = MARGIN.roundToPx()
            val placed = row.measure(limits.offset(2 * margin))
            layout(placed.width - 2 * margin, placed.height) { placed.place(-margin, 0) }
        },
        contentPadding = PaddingValues(horizontal = MARGIN),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(Status.entries) { status ->
            val on = filter.status == status
            FilterChip(on, { onChange(filter.copy(status = status.takeIf { !on })) }, { Text(status.label) })
        }
        item {
            val on = filter.downloaded
            FilterChip(on, { onChange(filter.copy(downloaded = !on)) }, { Text(stringResource(R.string.downloaded)) })
        }
    }
}

@Composable
private fun Sorting(
    count: Int,
    filter: Filter,
    onChange: (Filter) -> Unit,
) {
    var choosing by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Muted(pluralStringResource(R.plurals.books, count, count), Modifier.weight(1f))
        Box {
            val name = stringResource(filter.order.label)
            val label = stringResource(R.string.sort_by, name)
            TextButton({ choosing = true }, Modifier.semantics { contentDescription = label }) {
                Icon(painterResource(R.drawable.ic_sort), null, Modifier.padding(end = 6.dp).size(18.dp))
                Text(name)
            }
            DropdownMenu(choosing, onDismissRequest = { choosing = false }) {
                Order.entries.forEach { order ->
                    DropdownMenuItem(
                        text = { Text(stringResource(order.label)) },
                        onClick = {
                            choosing = false
                            onChange(filter.copy(order = order))
                        },
                        trailingIcon = { if (order == filter.order) Icon(painterResource(R.drawable.ic_check), null) },
                    )
                }
            }
        }
    }
}

@Composable
fun Loading() {
    var shows by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(500)
        shows = true
    }
    if (shows) CircularProgressIndicator(Modifier.padding(vertical = 48.dp).wrapContentWidth())
}

@Composable
fun SearchField(
    search: String,
    hint: String,
    onSearch: (() -> Unit)? = null,
    onChange: (String) -> Unit,
) {
    TextField(
        value = search,
        onValueChange = onChange,
        modifier = Modifier.fillMaxWidth(),
        textStyle = MaterialTheme.typography.bodyLarge,
        placeholder = { Text(hint, maxLines = 1) },
        leadingIcon = { Icon(painterResource(R.drawable.ic_search), null) },
        trailingIcon = {
            if (search.isNotEmpty()) {
                IconButton({ onChange("") }) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.clear)) }
            }
        },
        keyboardOptions = KeyboardOptions(imeAction = if (onSearch == null) ImeAction.Done else ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { onSearch?.invoke() }),
        singleLine = true,
        shape = CircleShape,
        colors =
            TextFieldDefaults.colors(
                focusedContainerColor = MaterialTheme.colorScheme.surface,
                unfocusedContainerColor = MaterialTheme.colorScheme.surface,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
            ),
    )
}

private val Order.label
    get() =
        when (this) {
            Order.Added -> R.string.order_added
            Order.Title -> R.string.order_title
            Order.Author -> R.string.order_author
            Order.Series -> R.string.order_series
        }

val Problem.text get() = if (this == Problem.Unreachable) R.string.not_saved else R.string.failed

@Composable
fun Notice(
    problem: Problem?,
    account: Account?,
    onSignIn: () -> Unit,
) {
    val signedOut = account?.signedIn == false
    if (problem == null && !signedOut) return
    val text =
        when {
            signedOut -> R.string.signed_out
            problem == Problem.Unreachable -> R.string.offline
            problem == Problem.Outdated -> R.string.outdated
            else -> R.string.failed
        }
    Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.secondaryContainer) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(text), Modifier.weight(1f).padding(vertical = 6.dp), style = MaterialTheme.typography.bodyMedium)
            if (signedOut) TextButton(onSignIn) { Text(stringResource(R.string.sign_in)) }
        }
    }
}
