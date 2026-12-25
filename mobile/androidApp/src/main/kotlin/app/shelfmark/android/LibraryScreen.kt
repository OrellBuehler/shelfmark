package app.shelfmark.android

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Account
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Filter
import app.shelfmark.library.Kind
import app.shelfmark.library.Order
import app.shelfmark.library.Problem
import app.shelfmark.library.summary
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryScreen(
    catalog: Catalog,
    onChoose: (Long) -> Unit,
    onBrowse: () -> Unit,
    onSignIn: () -> Unit,
    onAdd: (List<Uri>) -> Unit,
    onImports: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val add = rememberLauncherForActivityResult(OpenMultipleDocuments()) { if (it.isNotEmpty()) onAdd(it) }
    val imports by catalog.imports.all.collectAsState()
    val grid = rememberLazyGridState()
    val shown by catalog.shown.collectAsState()
    val filter by catalog.filter.collectAsState()
    val downloads by catalog.downloads.collectAsState()
    val problem by catalog.problem.collectAsState()
    val account by catalog.account.collectAsState()
    val hasAudio by catalog.hasAudio.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    var showsAccount by remember { mutableStateOf(false) }

    BackHandler(filter.pick != null) { catalog.browse(null) }
    LaunchedEffect(catalog) { snapshotFlow { filter }.drop(1).collect { grid.scrollToItem(0) } }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    val count = shown?.size ?: 0
                    val hint =
                        if (count ==
                            0
                        ) {
                            stringResource(R.string.search)
                        } else {
                            pluralStringResource(R.plurals.search_books, count, count)
                        }
                    SearchField(filter.search, hint) { catalog.show(filter.copy(search = it)) }
                },
                actions = {
                    if (account?.isAdmin == true) {
                        IconButton({ add.launch(arrayOf("*/*")) }) {
                            Icon(painterResource(R.drawable.ic_add), stringResource(R.string.add_books))
                        }
                    }
                    IconButton({ showsAccount = true }) {
                        Icon(painterResource(R.drawable.ic_person), stringResource(R.string.account))
                    }
                },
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
                GridCells.Adaptive(98.dp),
                Modifier.fillMaxSize(),
                grid,
                PaddingValues(16.dp, 0.dp, 16.dp, 16.dp + padding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(20.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Controls(filter, hasAudio, catalog::show, onBrowse = {
                            if (filter.pick ==
                                null
                            ) {
                                onBrowse()
                            } else {
                                catalog.browse(null)
                            }
                        })
                        Notice(problem, account, onSignIn)
                        if (imports.isNotEmpty()) TextButton(onImports) { Text(summary(imports)) }
                    }
                }
                items(shown.orEmpty(), { it.id }) { entry ->
                    BookCell(entry, downloads[entry.id], Modifier.animateItem()) { onChoose(entry.id) }
                }
                if (shown == null && problem == null) item(span = { GridItemSpan(maxLineSpan) }) { Loading() }
                if (shown?.isEmpty() == true && !refreshing) {
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        val filtered = filter != Filter(order = filter.order)
                        Text(
                            stringResource(if (filtered) R.string.no_matches else R.string.no_books),
                            Modifier.padding(vertical = 48.dp),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
            }
        }
    }
    account?.takeIf { showsAccount }?.let {
        AccountDialog(it, onDismiss = { showsAccount = false }) {
            showsAccount = false
            scope.launch { catalog.signOut() }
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Controls(
    filter: Filter,
    hasAudio: Boolean,
    onChange: (Filter) -> Unit,
    onBrowse: () -> Unit,
) {
    var choosing by remember { mutableStateOf(false) }
    val pick = filter.pick
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FilterChip(
            selected = pick != null,
            onClick = onBrowse,
            label = { Text(pick?.name ?: stringResource(R.string.browse), overflow = TextOverflow.Ellipsis, maxLines = 1) },
            trailingIcon =
                pick?.let {
                    {
                        Icon(
                            painterResource(R.drawable.ic_clear),
                            stringResource(R.string.all_books),
                            Modifier.size(16.dp),
                        )
                    }
                },
        )
        if (pick?.kind != Kind.Series) {
            Box {
                FilterChip(
                    selected = false,
                    onClick = { choosing = true },
                    label = { Text(stringResource(filter.order.label)) },
                    trailingIcon = { Icon(painterResource(R.drawable.ic_down), null, Modifier.size(16.dp)) },
                )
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
        FilterChip(
            selected = filter.downloaded,
            onClick = { onChange(filter.copy(downloaded = !filter.downloaded)) },
            label = { Text(stringResource(R.string.downloaded)) },
        )
        if (hasAudio) {
            FilterChip(
                selected = filter.audio,
                onClick = { onChange(filter.copy(audio = !filter.audio)) },
                label = { Text(stringResource(R.string.audiobooks)) },
            )
        }
    }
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
            else -> R.string.failed
        }
    Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.secondaryContainer) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(text), Modifier.weight(1f).padding(vertical = 6.dp), style = MaterialTheme.typography.bodyMedium)
            if (signedOut) TextButton(onSignIn) { Text(stringResource(R.string.sign_in)) }
        }
    }
}

@Composable
private fun BookCell(
    entry: Entry,
    progress: Float?,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    Column(modifier.clickable(onClick = onClick), Arrangement.spacedBy(2.dp)) {
        Box(Modifier.padding(bottom = 4.dp)) {
            Cover(entry)
            Row(Modifier.align(Alignment.BottomEnd).padding(6.dp), Arrangement.spacedBy(4.dp)) {
                if (entry.playable) {
                    val spot = Modifier.size(24.dp).background(Color.Black.copy(alpha = 0.55f), CircleShape)
                    Icon(painterResource(R.drawable.ic_audio), stringResource(R.string.audiobook), spot.padding(5.dp), Color.White)
                }
                Badge(entry, progress)
            }
        }
        Text(
            entry.title,
            overflow = TextOverflow.Ellipsis,
            maxLines = 1,
            style = MaterialTheme.typography.titleSmall,
        )
        Text(
            entry.byline,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            overflow = TextOverflow.Ellipsis,
            maxLines = 1,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun Badge(
    entry: Entry,
    progress: Float?,
) {
    if (progress == null && entry.file == null && !(entry.isAudiobook && entry.audioSaved)) return
    Box(Modifier.size(24.dp).background(MaterialTheme.colorScheme.primary, CircleShape), Alignment.Center) {
        if (progress != null) {
            CircularProgressIndicator({ progress }, Modifier.size(16.dp), MaterialTheme.colorScheme.onPrimary, 2.dp)
        } else {
            Icon(
                painterResource(R.drawable.ic_check),
                stringResource(R.string.downloaded),
                Modifier.size(16.dp),
                MaterialTheme.colorScheme.onPrimary,
            )
        }
    }
}

@Composable
private fun AccountDialog(
    account: Account,
    onDismiss: () -> Unit,
    onSignOut: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onSignOut) { Text(stringResource(R.string.sign_out)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.close)) } },
        title = { Text(account.name) },
        text = { Text(account.address + "\n\n" + stringResource(R.string.sign_out_hint)) },
    )
}
