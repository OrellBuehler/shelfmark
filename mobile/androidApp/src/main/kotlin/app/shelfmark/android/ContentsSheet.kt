package app.shelfmark.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Marking
import app.shelfmark.library.Quote
import app.shelfmark.library.Reading
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Place
import app.shelfmark.reader.ReaderEngine
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.takeWhile

private const val SHORTEST = 2
private const val MOST = 500
private const val PAUSE = 300L

@OptIn(ExperimentalMaterial3Api::class)
val FULL = setOf(SheetValue.Hidden, SheetValue.Expanded)

class Found(
    val chapter: String?,
    val before: String,
    val text: String,
    val after: String,
    val progress: Double,
    val spot: Any,
)

class Selected(
    val quote: Quote,
    val whole: Quote,
    val over: List<String>,
    val isLow: Boolean,
)

interface Pages : ReaderEngine {
    val hasText: Boolean get() = true
    val aloud: ReadAloud? get() = null
    val isRightToLeft: Boolean get() = false

    fun search(text: String): Flow<List<Found>>

    fun show(found: Found)

    fun clearFound()

    val selected: Selected?

    fun clearSelection()

    suspend fun pageEnd(): Place?

    fun isInLastSection(): Boolean

    fun isFixed() = true

    suspend fun draw(marks: List<Marking>)

    val showsNote: Boolean get() = false

    fun leaves(): Leaves
}

class Finder {
    var text by mutableStateOf("")
    var found by mutableStateOf(emptyList<Found>())
        private set
    var searches by mutableStateOf(false)
        private set
    private var last: String? = null
    val active get() = text.trim().length >= SHORTEST

    suspend fun find(pages: Pages) {
        if (text == last) return
        found = emptyList()
        searches = active
        last = null
        if (!active) return
        delay(PAUSE)
        pages.search(text.trim()).takeWhile { found.size < MOST }.collect { found += it }
        searches = false
        last = text
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ContentsSheet(
    pages: Pages,
    current: Chapter?,
    finder: Finder,
    reading: Reading,
    onSkip: () -> Unit,
    onDismiss: () -> Unit,
    onOpen: (Chapter) -> Unit,
    onShow: (Found) -> Unit,
    marks: @Composable () -> Unit,
) {
    var tab by remember { mutableIntStateOf(0) }
    LaunchedEffect(finder.text, pages) { finder.find(pages) }
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        Column(Modifier.fillMaxSize()) {
            if (pages.hasText) {
                Box(Modifier.padding(horizontal = 8.dp)) {
                    SearchField(finder.text, stringResource(R.string.search_book)) { finder.text = it }
                }
            }
            when {
                !finder.active -> {
                    PrimaryTabRow(tab, containerColor = Color.Transparent) {
                        listOf(R.string.contents, R.string.marks).forEachIndexed { index, label ->
                            Tab(tab == index, { tab = index }, text = { Text(stringResource(label)) })
                        }
                    }
                    if (tab == 0) Chapters(pages.chapters, current, reading, onSkip, onOpen) else marks()
                }

                finder.searches || finder.found.isNotEmpty() -> {
                    if (finder.searches) LinearProgressIndicator(Modifier.fillMaxWidth().padding(16.dp))
                    LazyColumn { items(finder.found) { FoundRow(it, reading.page(it.progress)) { onShow(it) } } }
                }

                else -> {
                    Text(stringResource(R.string.nothing_found), Modifier.align(Alignment.CenterHorizontally).padding(32.dp))
                }
            }
        }
    }
}

@Composable
private fun Chapters(
    chapters: List<Chapter>,
    current: Chapter?,
    reading: Reading,
    onSkip: () -> Unit,
    onOpen: (Chapter) -> Unit,
) {
    if (chapters.isEmpty()) {
        Text(stringResource(R.string.no_contents), Modifier.padding(16.dp), MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    var chooses by remember { mutableStateOf(false) }
    var counts by remember(chapters) { mutableStateOf(reading.counts(chapters)) }
    TextButton({ chooses = !chooses }, Modifier.padding(horizontal = 4.dp)) {
        Text(stringResource(if (chooses) R.string.done else R.string.leave_out))
    }
    if (chooses) {
        val muted = MaterialTheme.colorScheme.onSurfaceVariant
        Text(stringResource(R.string.leave_out_hint), Modifier.padding(16.dp, 0.dp, 16.dp, 8.dp), muted)
    }
    LazyColumn(state = rememberLazyListState((chapters.indexOf(current) - 2).coerceAtLeast(0))) {
        itemsIndexed(chapters) { index, chapter ->
            val counted = counts[index]
            val page = chapter.start?.let(reading::page)
            SheetRow(chapter.title, chapter.level, chapter == current, page, counted, counted.takeIf { chooses }) {
                if (chooses) {
                    reading.setCounts(chapters, index, !counted)
                    counts = reading.counts(chapters)
                    onSkip()
                } else {
                    onOpen(chapter)
                }
            }
        }
    }
}

@Composable
fun SheetRow(
    text: String,
    level: Int = 0,
    chosen: Boolean = false,
    page: Int? = null,
    counts: Boolean = true,
    checked: Boolean? = null,
    onClick: () -> Unit,
) {
    val color =
        when {
            !counts -> MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f)
            chosen -> MaterialTheme.colorScheme.primary
            else -> Color.Unspecified
        }
    Row(
        Modifier
            .fillMaxWidth()
            .then(
                if (checked == null) {
                    Modifier.clickable(onClick = onClick).semantics { selected = chosen }
                } else {
                    Modifier.toggleable(checked, role = Role.Checkbox) { onClick() }
                },
            ).padding(start = (16 + 16 * level).dp, end = 16.dp, top = 14.dp, bottom = 14.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        if (checked != null) Checkbox(checked, null)
        Text(text, Modifier.weight(1f), color)
        if (page != null) Text("$page", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun FoundRow(
    found: Found,
    page: Int?,
    onClick: () -> Unit,
) = PassageRow(found.chapter, page?.toString() ?: percent(found.progress), found.before, found.text, found.after, onClick = onClick)

@Composable
fun PassageRow(
    chapter: String?,
    at: String,
    before: String,
    text: String,
    after: String,
    lines: Int = 3,
    font: FontFamily? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.fillMaxWidth().clickable(enabled, onClick = onClick).padding(horizontal = 16.dp, vertical = 10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Text(
                chapter.orEmpty(),
                Modifier.weight(1f),
                color = muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodySmall,
            )
            Text(at, color = muted, style = MaterialTheme.typography.bodySmall)
        }
        Text(
            buildAnnotatedString {
                append(before)
                withStyle(SpanStyle(MaterialTheme.colorScheme.primary, fontWeight = FontWeight.Bold)) { append(text) }
                append(after)
            },
            fontFamily = font,
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
