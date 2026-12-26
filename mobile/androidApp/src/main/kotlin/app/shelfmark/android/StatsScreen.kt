package app.shelfmark.android

import android.text.format.DateFormat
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
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Cell
import app.shelfmark.library.Fact
import app.shelfmark.library.Finished
import app.shelfmark.library.Goal
import app.shelfmark.library.MonthRead
import app.shelfmark.library.Sheet
import app.shelfmark.library.Stats
import app.shelfmark.library.duration
import kotlinx.coroutines.launch
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StatsScreen(
    catalog: Catalog,
    onChoose: (Long) -> Unit,
    onWords: () -> Unit,
    onSignIn: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val grid = rememberLazyGridState()
    val stats by catalog.stats.collectAsState()
    val problem by catalog.problem.collectAsState()
    val account by catalog.account.collectAsState()
    val words by catalog.words.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    val background = MaterialTheme.colorScheme.background

    LaunchedEffect(catalog) { catalog.refreshStats() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.stats)) },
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
                GridCells.Adaptive(98.dp),
                Modifier.fillMaxSize(),
                grid,
                PaddingValues(16.dp, 0.dp, 16.dp, 16.dp + padding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(14.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                if (problem != null || account?.signedIn == false) wide { Notice(problem, account, onSignIn) }
                if (words.isNotEmpty()) wide { Words(words.size, remember(words) { catalog.due().size }, onWords) }
                val shown = stats
                if (shown != null) {
                    numbers(shown, catalog, onChoose)
                } else if (problem == null) {
                    wide { Loading() }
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

private fun LazyGridScope.wide(content: @Composable () -> Unit) = item(span = { GridItemSpan(maxLineSpan) }) { content() }

private fun LazyGridScope.numbers(
    stats: Stats,
    catalog: Catalog,
    onChoose: (Long) -> Unit,
) {
    wide { Goals(stats.aims.filter { it.isSet }) }
    if (stats.days.isEmpty()) {
        wide {
            Text(
                stringResource(R.string.no_stats),
                Modifier.padding(vertical = 24.dp),
                MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
    } else {
        wide { Totals(stats.totals) }
        wide { Month(stats) }
        wide { Months(stats.months) }
    }
    wide { Facts(stringResource(R.string.most_read), stats.books.map { it.fact }) }
    wide { Facts(stringResource(R.string.most_heard), stats.audiobooks.map { it.fact }) }
    wide { Facts(stringResource(R.string.years), stats.years.map { it.fact }) }
    wide { Facts(stringResource(R.string.devices), stats.devices.map { it.fact }) }
    if (stats.finished.isNotEmpty()) {
        wide { Title(stringResource(R.string.finished_books), Modifier.padding(top = 6.dp)) }
        items(stats.finished, { it.bookId }) { FinishedBook(it, catalog, onChoose) }
    }
}

@Composable
private fun Title(
    text: String,
    modifier: Modifier = Modifier,
) = Text(text, modifier.semantics { heading() }, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)

@Composable
private fun Panel(content: @Composable () -> Unit) =
    Surface(Modifier.fillMaxWidth(), RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surface) {
        Box(Modifier.padding(16.dp), Alignment.TopCenter) { Column(Modifier.widthIn(max = 520.dp).fillMaxWidth()) { content() } }
    }

@Composable
private fun Words(
    all: Int,
    due: Int,
    onOpen: () -> Unit,
) = Panel {
    Row(Modifier.fillMaxWidth().clickable(onClick = onOpen), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Title(stringResource(R.string.words))
            Muted(
                pluralStringResource(R.plurals.words_kept, all, all) +
                    if (due > 0) " · " + stringResource(R.string.words_due, due) else "",
            )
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
        Box(Modifier.padding(bottom = 8.dp).size(64.dp), Alignment.Center) {
            CircularProgressIndicator(
                { goal.part },
                Modifier.fillMaxSize().clearAndSetSemantics {},
                MaterialTheme.colorScheme.primary,
                7.dp,
                MaterialTheme.colorScheme.outlineVariant,
                gapSize = 0.dp,
            )
            if (goal.isReached) {
                Icon(painterResource(R.drawable.ic_check), stringResource(R.string.day_reached), tint = MaterialTheme.colorScheme.primary)
            }
        }
        Text(goal.doneText, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        Muted(stringResource(R.string.goal_of, goal.text))
        Muted(goal.kind.period)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Totals(totals: List<Fact>) =
    Panel {
        FlowRow(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(14.dp), maxItemsInEachRow = 2) {
            totals.forEach { (name, value) ->
                Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}) {
                    Text(value, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleLarge)
                    Muted(name)
                }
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
            cell.read != null -> someReading()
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

@Composable
private fun someReading() = MaterialTheme.colorScheme.run { primary.copy(alpha = 0.45f).compositeOver(surface) }

@Composable
private fun Dot(
    color: Color,
    modifier: Modifier = Modifier,
) = Box(modifier.size(5.dp).background(color, CircleShape))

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
            Box(Modifier.size(12.dp).background(if (hasGoal) someReading() else MaterialTheme.colorScheme.primary, square))
        }
        if (sheet.cells.any { it.finished.isNotEmpty() }) {
            LegendEntry(R.string.day_finished) { Dot(MaterialTheme.colorScheme.onSurface) }
        }
    }
}

@Composable
private fun LegendEntry(
    text: Int,
    sign: @Composable () -> Unit,
) = Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
    sign()
    Muted(stringResource(text))
}

@Composable
private fun Months(months: List<MonthRead>) {
    val most = months.maxByOrNull { it.total }?.takeIf { it.total > 0 } ?: return
    var chosen by remember(months) { mutableStateOf<MonthRead?>(null) }
    val shown = chosen
    Panel {
        Title(stringResource(R.string.time_per_month))
        Muted(
            if (shown == null) {
                stringResource(R.string.most_in, most.first.date("MMMMy"), duration(most.total))
            } else {
                stringResource(R.string.on_day, shown.first.date("MMMMy"), shown.text)
            },
        )
        Row(Modifier.padding(top = 16.dp).height(112.dp)) {
            months.forEach { month ->
                val text = stringResource(R.string.on_day, month.first.date("MMMMy"), month.text)
                Box(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .selectable(month == shown) { chosen = month.takeIf { it != shown } }
                        .clearAndSetSemantics { contentDescription = text },
                    Alignment.BottomCenter,
                ) {
                    if (month.total > 0) {
                        val color = if (shown == null || month == shown) MaterialTheme.colorScheme.primary else someReading()
                        Column(
                            Modifier
                                .padding(horizontal = 4.dp)
                                .widthIn(max = 24.dp)
                                .fillMaxWidth()
                                .fillMaxHeight((month.total.toFloat() / most.total).coerceAtLeast(0.04f))
                                .clip(RoundedCornerShape(topStart = 4.dp, topEnd = 4.dp)),
                            Arrangement.spacedBy(2.dp),
                        ) {
                            if (month.listened > 0) Box(Modifier.weight(month.listened.toFloat()).fillMaxWidth().background(stripes(color)))
                            if (month.seconds > 0) Box(Modifier.weight(month.seconds.toFloat()).fillMaxWidth().background(color))
                        }
                    }
                }
            }
        }
        HorizontalDivider()
        Row(Modifier.padding(top = 4.dp).clearAndSetSemantics {}) {
            months.forEach { month ->
                Text(
                    month.first.date("LLL").take(1),
                    Modifier.weight(1f),
                    MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (months.any { it.listened > 0 }) {
            val sign = Modifier.size(12.dp).clip(RoundedCornerShape(3.dp))
            Row(Modifier.padding(top = 10.dp).clearAndSetSemantics {}, Arrangement.spacedBy(16.dp)) {
                LegendEntry(R.string.day_read) { Box(sign.background(MaterialTheme.colorScheme.primary)) }
                LegendEntry(R.string.listened) { Box(sign.background(stripes(MaterialTheme.colorScheme.primary))) }
            }
        }
    }
}

@Composable
private fun stripes(color: Color): Brush {
    val end = with(LocalDensity.current) { 4.dp.toPx() }
    val light = color.copy(alpha = 0.35f)
    return Brush.linearGradient(
        0f to color,
        0.5f to color,
        0.5f to light,
        1f to light,
        start = Offset.Zero,
        end = Offset(end, end),
        tileMode = TileMode.Repeated,
    )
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
private fun Facts(
    title: String,
    facts: List<Fact>,
) {
    if (facts.isEmpty()) return
    Panel {
        Title(title)
        facts.forEach { (name, value) ->
            Column(Modifier.padding(top = 10.dp).semantics(mergeDescendants = true) {}) {
                Text(name, overflow = TextOverflow.Ellipsis, maxLines = 1)
                Muted(value)
            }
        }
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

private fun Long.date(parts: String): String {
    val pattern = DateFormat.getBestDateTimePattern(Locale.getDefault(), parts)
    return LocalDate.ofEpochDay(this).format(DateTimeFormatter.ofPattern(pattern))
}
