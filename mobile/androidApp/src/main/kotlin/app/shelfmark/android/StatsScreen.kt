package app.shelfmark.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Bar
import app.shelfmark.library.Catalog
import app.shelfmark.library.Cell
import app.shelfmark.library.DeviceRead
import app.shelfmark.library.Entry
import app.shelfmark.library.Fact
import app.shelfmark.library.Finished
import app.shelfmark.library.Goal
import app.shelfmark.library.GoalKind
import app.shelfmark.library.Sheet
import app.shelfmark.library.Stats
import app.shelfmark.library.Term
import app.shelfmark.library.counted
import app.shelfmark.library.duration
import kotlinx.coroutines.launch
import java.time.DayOfWeek
import java.time.format.TextStyle
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StatsScreen(
    catalog: Catalog,
    onChoose: (Long) -> Unit,
    onWords: () -> Unit,
    onHighlights: () -> Unit,
    onSignIn: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val grid = rememberLazyGridState()
    val stats by catalog.stats.collectAsState()
    val problem by catalog.problem.collectAsState()
    val account by catalog.account.collectAsState()
    val words by catalog.words.collectAsState()
    val highlights by catalog.highlights.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    val background = MaterialTheme.colorScheme.background

    LaunchedEffect(catalog) { catalog.refreshStats() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.stats), fontWeight = FontWeight.Bold) },
                actions = { if (stats != null) TextButton({ editing = true }) { Text(stringResource(R.string.edit_goals)) } },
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
                    catalog.refreshStats()
                    refreshing = false
                }
            },
            modifier = Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
        ) {
            LazyVerticalGrid(
                COVERS,
                Modifier.fillMaxSize(),
                grid,
                PaddingValues(16.dp, 0.dp, 16.dp, 16.dp + padding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(14.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                if (problem != null || account?.signedIn == false) wide { Notice(problem, account, onSignIn) }
                val shown = stats
                val kept: @Composable () -> Unit = {
                    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        if (words.isNotEmpty()) Words(words.size, remember(words) { catalog.due().size }, onWords)
                        if (highlights.isNotEmpty()) More(stringResource(R.string.marks), counted(highlights), onHighlights)
                    }
                }
                if (shown != null) {
                    numbers(shown, catalog, kept, onChoose)
                } else {
                    wide(kept)
                    if (problem == null) wide { Loading() }
                }
            }
        }
    }
    stats?.takeIf { editing }?.let { shown ->
        GoalsDialog(shown.aims, onDismiss = { editing = false }) { goals ->
            editing = false
            if (goals.isNotEmpty()) scope.launch { catalog.setGoals(goals) }
        }
    }
}

private fun LazyGridScope.numbers(
    stats: Stats,
    catalog: Catalog,
    kept: @Composable () -> Unit,
    onChoose: (Long) -> Unit,
) {
    wide { Goals(stats.aims.filter { it.isSet }) }
    if (stats.days.isEmpty()) {
        wide { Remark(stringResource(R.string.no_stats)) }
    } else {
        wide { Periods(stats) }
        wide { Month(stats) }
        wide { Weekdays(stats) }
    }
    wide(kept)
    if (stats.books.isNotEmpty()) {
        wide {
            Ranking(
                R.string.most_read,
                stats.books.map { Ranked(it.fact, it.seconds, it.entry, catalog.find(it.bookId)) },
                onChoose,
            )
        }
    }
    if (stats.audiobooks.isNotEmpty()) {
        wide {
            Ranking(
                R.string.most_heard,
                stats.audiobooks.map { Ranked(it.fact, it.listened, it.entry, catalog.find(it)) },
                onChoose,
            )
        }
    }
    if (stats.days.isNotEmpty()) wide { AllTime(stats) }
    if (stats.devices.isNotEmpty()) wide { Devices(stats.devices) }
    if (stats.finished.isNotEmpty()) {
        wide { Title(stringResource(R.string.finished_books), Modifier.padding(top = 6.dp)) }
        items(stats.finished, { it.bookId }) { FinishedBook(it, catalog, onChoose) }
    }
}

@Composable
private fun Periods(stats: Stats) {
    var term by rememberSaveable { mutableStateOf(Term.Week) }
    var back by rememberSaveable { mutableIntStateOf(0) }
    var pages by rememberSaveable { mutableStateOf(false) }
    val period = remember(stats, term, back) { stats.period(term, back) }
    var chosen by remember(period) { mutableStateOf<Bar?>(null) }
    val bar = chosen
    val day = { one: Bar -> one.first.date(if (term == Term.Year) "MMMMy" else "EEEEdMMMM") }
    Panel {
        Segments(Term.entries, term, { it.label }) {
            term = it
            back = 0
        }
        Row(Modifier.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton({ back++ }, enabled = back < stats.back(term)) {
                Icon(painterResource(R.drawable.ic_previous), stringResource(R.string.earlier))
            }
            Text(
                when (term) {
                    Term.Week -> "${period.first.date("dMMM")} – ${period.last.date("dMMM")}"
                    Term.Month -> period.first.date("MMMMy")
                    Term.Year -> period.first.date("y")
                },
                Modifier.weight(1f),
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            )
            IconButton({ back-- }, enabled = back > 0) {
                Icon(painterResource(R.drawable.ic_next), stringResource(R.string.later))
            }
        }
        FlowRow(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, itemVerticalAlignment = Alignment.CenterVertically) {
            Text(
                when {
                    bar != null && pages -> pluralStringResource(R.plurals.count_pages, bar.pages.toInt(), bar.pages.toInt())
                    bar != null -> duration(bar.total)
                    pages -> pluralStringResource(R.plurals.pages_a_day, period.averagePages, period.averagePages)
                    else -> stringResource(R.string.a_day, period.averageText)
                },
                fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.headlineSmall,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!pages, { pages = false }, { Text(stringResource(R.string.time)) })
                FilterChip(pages, { pages = true }, { Text(stringResource(R.string.pages)) })
            }
        }
        Muted(if (bar != null) day(bar) else period.change.takeIf { !pages }.orEmpty(), Modifier.heightIn(min = 18.dp))
        val goal = stats.aims.find { it.kind == if (pages) GoalKind.Pages else GoalKind.Minutes }
        Column(Modifier.padding(top = 12.dp)) {
            Bars(
                period.bars,
                128.dp,
                label = { index, one ->
                    when (term) {
                        Term.Week -> one.first.weekday()
                        Term.Month -> if (index % 7 == 0) "${index + 1}" else ""
                        Term.Year -> one.first.date("LLL").take(1)
                    }
                },
                pages = pages,
                goal = if (term == Term.Year) 0 else goal?.amount ?: 0,
                chosen = bar,
                describe = { stringResource(R.string.on_day, day(it), it.text) },
            ) { chosen = it.takeIf { it != bar } }
        }
        if (!pages && period.bars.any { it.listened > 0 }) ListenedLegend()
        Facts(period.facts, Modifier.padding(top = 16.dp))
    }
}

@Composable
private fun Weekdays(stats: Stats) =
    Panel {
        Title(stringResource(R.string.weekdays), hint = stats.favorite)
        Column(Modifier.padding(top = 12.dp)) {
            Bars(stats.weekdays, 88.dp, { _, bar -> bar.first.weekday() }, describe = {
                stringResource(R.string.on_day, it.first.date("EEEE"), it.text)
            })
        }
        if (stats.listened > 0) ListenedLegend()
    }

private class Ranked(
    val fact: Fact,
    val amount: Long,
    val known: Entry,
    val entry: Entry?,
)

@Composable
private fun Ranking(
    title: Int,
    all: List<Ranked>,
    onChoose: (Long) -> Unit,
) {
    var open by rememberSaveable { mutableStateOf(false) }
    val most = all.maxOf { it.amount }.coerceAtLeast(1)
    Panel {
        Title(stringResource(title))
        all.take(if (open) all.size else FEW).forEach { one ->
            val (name, value) = one.fact
            val entry = one.entry
            Row(
                Modifier
                    .padding(top = 12.dp)
                    .fillMaxWidth()
                    .clickable(enabled = entry != null) { entry?.let { onChoose(it.id) } }
                    .semantics(mergeDescendants = true) {},
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Cover(entry ?: one.known, Modifier.width(40.dp), titled = false)
                Column(Modifier.weight(1f)) {
                    Text(name, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
                    LinearProgressIndicator(
                        { one.amount.toFloat() / most },
                        Modifier.padding(vertical = 6.dp).fillMaxWidth().clearAndSetSemantics {},
                        trackColor = Color.Transparent,
                        gapSize = 0.dp,
                        drawStopIndicator = {},
                    )
                    Muted(value)
                }
            }
        }
        if (all.size > FEW) {
            TextButton(
                { open = !open },
                Modifier.offset((-12).dp),
            ) { Text(stringResource(if (open) R.string.show_less else R.string.show_more)) }
        }
    }
}

private const val FEW = 3

@Composable
private fun AllTime(stats: Stats) =
    Panel {
        Title(stringResource(R.string.all_time))
        Facts(stats.totals + stats.records, Modifier.padding(top = 12.dp))
        if (stats.years.isNotEmpty()) {
            Title(stringResource(R.string.years), Modifier.padding(top = 20.dp))
            stats.years.forEach { FactLine(it.fact) }
        }
    }

@Composable
private fun FactLine(fact: Fact) =
    Column(Modifier.padding(top = 10.dp).semantics(mergeDescendants = true) {}) {
        Text(fact.name, overflow = TextOverflow.Ellipsis, maxLines = 1)
        Muted(fact.value)
    }

@Composable
private fun Devices(devices: List<DeviceRead>) =
    Panel {
        Title(stringResource(R.string.devices))
        devices.forEach { device ->
            val last = device.lastDay?.let { stringResource(R.string.last_used, it.date("dMMM")) }
            FactLine(Fact(device.name, listOfNotNull(device.text, device.recentText, last).joinToString(" · ")))
        }
    }

@Composable
private fun Words(
    all: Int,
    due: Int,
    onOpen: () -> Unit,
) = More(
    stringResource(R.string.words),
    pluralStringResource(R.plurals.words_kept, all, all) + if (due > 0) " · " + stringResource(R.string.words_due, due) else "",
    onOpen,
)

@Composable
private fun More(
    title: String,
    text: String,
    onOpen: () -> Unit,
) = Panel {
    Row(Modifier.fillMaxWidth().clickable(onClick = onOpen), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Title(title)
            Muted(text)
        }
        Icon(painterResource(R.drawable.ic_next), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun Goals(goals: List<Goal>) =
    Panel {
        if (goals.isEmpty()) Muted(stringResource(R.string.no_goals))
        goals.chunked(3).forEachIndexed { index, row ->
            Row(Modifier.padding(top = if (index == 0) 0.dp else 16.dp), Arrangement.spacedBy(8.dp)) {
                row.forEach { GoalRing(it, Modifier.weight(1f)) }
            }
        }
    }

@Composable
private fun GoalRing(
    goal: Goal,
    modifier: Modifier,
) {
    Column(modifier.semantics(mergeDescendants = true) {}, horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.padding(bottom = 8.dp)) { Ring(goal, 64.dp) }
        Text(goal.doneText, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        Muted(stringResource(R.string.goal_of, goal.text), align = TextAlign.Center)
        Muted(goal.kind.period, align = TextAlign.Center)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Facts(
    facts: List<Fact>,
    modifier: Modifier = Modifier,
) = FlowRow(modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Arrangement.spacedBy(14.dp), maxItemsInEachRow = 2) {
    facts.forEach { (name, value) ->
        Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}) {
            Text(value, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleLarge)
            Muted(name)
        }
    }
}

@Composable
private fun Month(stats: Stats) {
    var back by remember { mutableIntStateOf(0) }
    val sheet = remember(stats, back) { stats.sheet(back) }
    var chosen by remember(sheet) { mutableStateOf<Cell?>(null) }
    val cell = chosen
    Panel {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) { Title(sheet.first.date("MMMMy")) }
            IconButton({ back++ }, enabled = back < stats.monthsBack) {
                Icon(painterResource(R.drawable.ic_previous), stringResource(R.string.previous_month))
            }
            IconButton({ back-- }, enabled = back > 0) {
                Icon(painterResource(R.drawable.ic_next), stringResource(R.string.next_month))
            }
        }
        Muted(if (cell == null) sheet.text else stringResource(R.string.on_day, cell.day.date("dMMMM"), cell.text))
        Row(Modifier.padding(top = 12.dp, bottom = 4.dp).clearAndSetSemantics {}) {
            DayOfWeek.entries.forEach { day ->
                Text(
                    day.initial(),
                    Modifier.weight(1f),
                    MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        Days(sheet, stats.hasDailyGoal, cell) { chosen = it.takeIf { it != cell } }
        Legend(sheet, stats.hasDailyGoal)
    }
}

@Composable
private fun Days(
    sheet: Sheet,
    hasGoal: Boolean,
    chosen: Cell?,
    onChoose: (Cell) -> Unit,
) {
    (List(sheet.blanks) { null } + sheet.cells).chunked(7).forEach { week ->
        Row {
            for (column in 0..6) {
                val cell = week.getOrNull(column)
                Box(Modifier.weight(1f).aspectRatio(1f).padding(2.dp)) {
                    if (cell != null) DayCell(cell, hasGoal, cell == chosen) { onChoose(cell) }
                }
            }
        }
    }
}

@Composable
private fun DayCell(
    cell: Cell,
    hasGoal: Boolean,
    chosen: Boolean,
    onChoose: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(10.dp)
    val strong = cell.read != null && (!hasGoal || cell.read?.met == true)
    val color =
        when {
            strong -> colors.primary
            cell.read != null -> faded()
            else -> Color.Transparent
        }
    val ink =
        when {
            strong -> colors.onPrimary
            cell.isAhead -> colors.outlineVariant
            else -> colors.onSurface
        }
    val text = stringResource(R.string.on_day, cell.day.date("dMMMM"), cell.text)
    Box(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(color)
            .border(2.dp, if (chosen) colors.onSurface else Color.Transparent, shape)
            .selectable(chosen, enabled = !cell.isAhead, onClick = onChoose)
            .clearAndSetSemantics { contentDescription = text },
        Alignment.Center,
    ) {
        Text("${cell.number}", color = ink, style = MaterialTheme.typography.bodyMedium)
        if (cell.finished.isNotEmpty()) Dot(ink, Modifier.align(Alignment.BottomCenter).padding(bottom = 4.dp))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Legend(
    sheet: Sheet,
    hasGoal: Boolean,
) {
    val square = RoundedCornerShape(3.dp)
    FlowRow(Modifier.padding(top = 10.dp).clearAndSetSemantics {}, Arrangement.spacedBy(16.dp)) {
        if (hasGoal) {
            LegendEntry(R.string.day_reached) { Box(Modifier.size(12.dp).background(MaterialTheme.colorScheme.primary, square)) }
        }
        LegendEntry(R.string.day_read) {
            Box(Modifier.size(12.dp).background(if (hasGoal) faded() else MaterialTheme.colorScheme.primary, square))
        }
        if (sheet.cells.any { it.finished.isNotEmpty() }) {
            LegendEntry(R.string.day_finished) { Dot(MaterialTheme.colorScheme.onSurface) }
        }
    }
}

@Composable
private fun FinishedBook(
    book: Finished,
    catalog: Catalog,
    onChoose: (Long) -> Unit,
) {
    val entry = remember(book) { catalog.find(book.bookId) }
    Column(Modifier.clickable(enabled = entry != null) { onChoose(book.bookId) }, Arrangement.spacedBy(2.dp)) {
        Cover(entry ?: book.entry, Modifier.padding(bottom = 4.dp))
        Text(book.name, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
        Muted(book.day.date("dMMMy"))
    }
}

@Composable
private fun GoalsDialog(
    before: List<Goal>,
    onDismiss: () -> Unit,
    onSave: (List<Goal>) -> Unit,
) {
    var goals by remember { mutableStateOf(before) }
    val change = { goal: Goal -> goals = goals.map { if (it.kind == goal.kind) goal else it } }
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton({ onSave(goals - before.toSet()) }) { Text(stringResource(R.string.save)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.goals)) },
        text = {
            Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
                goals.forEach { goal ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(goal.kind.label, color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.bodyLarge)
                            Text(goal.text)
                        }
                        IconButton({ change(goal.less()) }, enabled = goal.isSet) {
                            Icon(painterResource(R.drawable.ic_less), stringResource(R.string.less, goal.kind.label))
                        }
                        IconButton({ change(goal.more()) }) {
                            Icon(painterResource(R.drawable.ic_more), stringResource(R.string.more, goal.kind.label))
                        }
                    }
                }
            }
        },
    )
}

private fun DayOfWeek.initial() = getDisplayName(TextStyle.NARROW, Locale.getDefault())
