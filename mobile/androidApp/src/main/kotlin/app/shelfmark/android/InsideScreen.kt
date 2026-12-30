package app.shelfmark.android

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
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
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Passage
import app.shelfmark.library.Volume
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

private const val SHOWN = 3
private const val SHORT = 3

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun InsideScreen(
    catalog: Catalog,
    library: Library,
    search: String,
    onOpen: (OpenBook) -> Unit,
    onChoose: (Long) -> Unit,
    onSignIn: () -> Unit,
    onBack: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val list = rememberLazyListState()
    val found by catalog.inside.found.collectAsState()
    val downloads by catalog.downloads.collectAsState()
    val account by catalog.account.collectAsState()
    var text by rememberSaveable { mutableStateOf(search) }
    var whole by rememberSaveable { mutableStateOf(emptyList<Long>()) }
    var tries by remember { mutableIntStateOf(0) }
    var opens by remember { mutableStateOf(false) }
    val background = MaterialTheme.colorScheme.background

    val open = { volume: Volume, passage: Passage ->
        val entry = catalog.find(volume)
        if (entry == null) {
            onChoose(volume.entry.id)
        } else {
            opens = true
            scope.launch {
                library.open(entry, passage.quote)?.let(onOpen)
                opens = false
            }
        }
    }

    LaunchedEffect(text, tries) { catalog.inside.search(text) }
    LaunchedEffect(catalog) {
        snapshotFlow { found?.search }.drop(1).collect {
            whole = emptyList()
            list.scrollToItem(0)
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    SearchField(text, stringResource(R.string.search_inside), onSearch = {
                        focus.clearFocus()
                        tries++
                    }) { text = it }
                },
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        bottomBar = bar,
    ) { padding ->
        LazyColumn(
            Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
            list,
            PaddingValues(MARGIN, 8.dp, MARGIN, 16.dp + padding.calculateBottomPadding()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val shown = found
            when {
                text.isBlank() -> {
                    item { Remark(stringResource(R.string.inside_hint)) }
                }

                shown == null -> {
                    item { Loading() }
                }

                shown.problem != null -> {
                    item {
                        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
                            Notice(shown.problem, account, onSignIn)
                            if (account?.signedIn != false) FilledTonalButton({ tries++ }) { Text(stringResource(R.string.try_again)) }
                        }
                    }
                }

                else -> {
                    if (shown.left > 0) {
                        item { Muted(pluralStringResource(R.plurals.books_left, shown.left, shown.left), align = TextAlign.Center) }
                    }
                    if (shown.closest) item { Muted(stringResource(R.string.closest), align = TextAlign.Center) }
                    items(shown.volumes, { it.entry.id }) { volume ->
                        VolumePanel(
                            volume,
                            downloads[volume.entry.id],
                            enabled = !opens,
                            all = volume.entry.id in whole,
                            onAll = { whole = whole + volume.entry.id },
                            onChoose = { onChoose(volume.entry.id) },
                        ) { open(volume, it) }
                    }
                    if (shown.more) item { Muted(stringResource(R.string.more_passages), align = TextAlign.Center) }
                    if (shown.volumes.isEmpty()) {
                        item {
                            val isShort = text.trim().length < SHORT
                            val unread = shown.unread.takeIf { it > 0 && !isShort }
                            Remark(
                                listOfNotNull(
                                    stringResource(if (isShort) R.string.inside_hint else R.string.no_passages),
                                    unread?.let { pluralStringResource(R.plurals.unread_books, it, it) },
                                ).joinToString("\n\n"),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun VolumePanel(
    volume: Volume,
    progress: Float?,
    enabled: Boolean,
    all: Boolean,
    onAll: () -> Unit,
    onChoose: () -> Unit,
    onOpen: (Passage) -> Unit,
) {
    val shown = if (all) volume.passages else volume.passages.take(SHOWN)
    Surface(Modifier.widthIn(max = 640.dp).fillMaxWidth(), RoundedCornerShape(20.dp), MaterialTheme.colorScheme.surface) {
        Column(Modifier.padding(bottom = 8.dp)) {
            BookLine(volume.entry, progress, inset = PaddingValues(16.dp, 16.dp, 16.dp, 6.dp), onClick = onChoose)
            shown.forEach { passage ->
                PassageRow(
                    chapter = passage.quote.chapter,
                    at = passage.page?.let { stringResource(R.string.page, it) } ?: percent(passage.quote.place.totalProgression),
                    before = passage.before,
                    text = passage.text,
                    after = passage.after,
                    lines = 6,
                    font = FontFamily.Serif,
                    enabled = enabled,
                ) { onOpen(passage) }
            }
            if (shown.size < volume.passages.size) {
                Box(Modifier.padding(horizontal = 4.dp)) {
                    TextButton(onAll) { Text(stringResource(R.string.show_passages, volume.passages.size - shown.size)) }
                }
            }
        }
    }
}
