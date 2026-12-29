package app.shelfmark.android

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Lane
import app.shelfmark.library.Stats
import app.shelfmark.library.Term
import app.shelfmark.library.duration
import app.shelfmark.library.summary
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    catalog: Catalog,
    library: Library,
    onChoose: (Long) -> Unit,
    onOpen: (OpenBook) -> Unit,
    onLane: (Lane) -> Unit,
    onInsights: () -> Unit,
    onHighlights: () -> Unit,
    onSettings: () -> Unit,
    onSignIn: () -> Unit,
    onImports: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val add = rememberLauncherForActivityResult(OpenMultipleDocuments()) { if (it.isNotEmpty()) library.add(it) }
    val imports by catalog.imports.all.collectAsState()
    val lanes by catalog.lanes.collectAsState()
    val shown by catalog.shown.collectAsState()
    val stats by catalog.stats.collectAsState()
    val remembered by catalog.remembered.collectAsState()
    val openMarked = opening(library, onOpen)
    val downloads by catalog.downloads.collectAsState()
    val problem by catalog.problem.collectAsState()
    val account by catalog.account.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    val background = MaterialTheme.colorScheme.background

    LaunchedEffect(catalog) { catalog.refreshStats() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.home), fontWeight = FontWeight.Bold) },
                actions = {
                    if (account?.isAdmin == true) {
                        IconButton({ add.launch(arrayOf("*/*")) }) {
                            Icon(painterResource(R.drawable.ic_add), stringResource(R.string.add_books))
                        }
                    }
                    IconButton(onSettings) { Icon(painterResource(R.drawable.ic_settings), stringResource(R.string.settings)) }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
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
                    catalog.refreshStats()
                    refreshing = false
                }
            },
            modifier = Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
        ) {
            LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = 16.dp + padding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                if (problem != null || account?.signedIn == false) {
                    item { Box(Modifier.padding(horizontal = MARGIN)) { Notice(problem, account, onSignIn) } }
                }
                if (imports.isNotEmpty()) item { TextButton(onImports) { Text(summary(imports)) } }
                item { ContinueRow(catalog, library, onOpen) }
                stats?.takeIf(catalog::isToday)?.let { found ->
                    item { Box(Modifier.padding(horizontal = MARGIN)) { Today(found, onInsights) } }
                }
                remembered?.let { mark ->
                    val entry = catalog.find(mark.book) ?: return@let
                    val read = { openMarked(entry, mark) }
                    item { Box(Modifier.padding(horizontal = MARGIN)) { Remembered(mark, entry, read, onHighlights) } }
                }
                items(lanes, { it.lane }) { (lane, books) ->
                    Strip(lane.label, if (lane.all == null) null else ({ onLane(lane) })) { books(books, downloads, onChoose) }
                }
                if (lanes.isEmpty() && shown == null && problem == null) item { Loading() }
                if (lanes.isEmpty() && shown != null) item { Remark(stringResource(R.string.no_books)) }
            }
        }
    }
}

@Composable
private fun Today(
    stats: Stats,
    onClick: () -> Unit,
) = Panel(onClick) {
    val week = remember(stats) { stats.period(Term.Week, 0) }
    val goal = stats.daily
    FlowRow(
        Modifier.fillMaxWidth(),
        Arrangement.SpaceBetween,
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Row(Modifier.padding(end = 16.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            if (goal != null) Ring(goal, 64.dp)
            Column {
                Muted(stringResource(R.string.today))
                Text(
                    goal?.doneText ?: duration(week.bars.last { !it.isAhead }.total),
                    fontWeight = FontWeight.SemiBold,
                    style = MaterialTheme.typography.titleLarge,
                )
                if (goal != null) Muted(stringResource(R.string.goal_of, goal.text))
                if (stats.streak > 0) Muted(pluralStringResource(R.plurals.in_a_row, stats.streak, stats.streak))
            }
        }
        Column(Modifier.width(132.dp)) { Bars(week.bars, 52.dp, { _, bar -> bar.first.weekday() }) }
    }
}
