package app.shelfmark.android

import android.os.Build
import android.text.format.Formatter
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SheetValue
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Kind
import app.shelfmark.library.Pick
import app.shelfmark.library.Status
import app.shelfmark.library.duration
import coil3.compose.AsyncImage
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BookScreen(
    catalog: Catalog,
    library: Library,
    id: Long,
    onOpen: (OpenBook) -> Unit,
    onChoose: (Long) -> Unit,
    onBrowse: (Pick) -> Unit,
    onEdit: () -> Unit,
    onBack: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val account by catalog.account.collectAsState()
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(id) { catalog.sync() }
    val found by remember(id) { catalog.entry(id) }.collectAsState(null)
    val scroll = rememberScrollState()
    val solid by remember { derivedStateOf { scroll.value > 200 } }
    val browse = { kind: Kind, name: String -> onBrowse(Pick(kind, name)) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { if (solid) Text(found?.title.orEmpty(), overflow = TextOverflow.Ellipsis, maxLines = 1) },
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
                },
                actions = {
                    if (account?.isAdmin == true && found?.isAudiobook == false) {
                        IconButton(onEdit) { Icon(painterResource(R.drawable.ic_edit), stringResource(R.string.edit)) }
                    }
                },
                colors =
                    TopAppBarDefaults.topAppBarColors(
                        containerColor = if (solid) MaterialTheme.colorScheme.background else Color.Transparent,
                    ),
            )
        },
        bottomBar = bar,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        val entry = found ?: return@Scaffold
        val about by remember(id) { catalog.about(id) }.collectAsState("")
        Box(Modifier.fillMaxSize().verticalScroll(scroll)) {
            Backdrop(entry)
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(top = padding.calculateTopPadding(), bottom = 24.dp + padding.calculateBottomPadding()),
                Arrangement.spacedBy(20.dp),
                Alignment.CenterHorizontally,
            ) {
                Column(Modifier.padding(horizontal = 24.dp), Arrangement.spacedBy(20.dp), Alignment.CenterHorizontally) {
                    Cover(entry, Modifier.width(168.dp).shadow(16.dp, RoundedCornerShape(8.dp)), width = 800)
                    Heading(entry, browse)
                    Actions(catalog, library, entry, onOpen)
                    Opinion(catalog, entry)
                    if (about.isNotEmpty()) About(about)
                    Highlights(catalog, entry)
                    Downloads(catalog, entry)
                    if (!entry.isAudiobook) Deliveries(catalog, entry, snackbar)
                    Details(catalog, entry)
                    Tags(entry.tags) { browse(Kind.Tags, it) }
                }
                More(catalog, entry, onChoose, onBrowse)
            }
        }
    }
}

@Composable
private fun Backdrop(entry: Entry) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !entry.pictured) return
    val background = MaterialTheme.colorScheme.background
    val image = remember(entry.id, entry.lastModified) { CoverImage(entry, 400) }
    val shade = Brush.verticalGradient(listOf(background.copy(alpha = 0.55f), background))
    Box(Modifier.fillMaxWidth().height(380.dp).clipToBounds()) {
        AsyncImage(image, null, Modifier.fillMaxSize().blur(48.dp), contentScale = ContentScale.Crop)
        Box(Modifier.fillMaxSize().background(shade))
    }
}

@Composable
private fun Heading(
    entry: Entry,
    onBrowse: (Kind, String) -> Unit,
) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(entry.title, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
        entry.authors.forEach { author ->
            Text(author, Modifier.clickable { onBrowse(Kind.Authors, author) }.padding(4.dp), MaterialTheme.colorScheme.primary)
        }
        entry.series?.let { series ->
            Text(
                entry.place.orEmpty(),
                Modifier.clickable { onBrowse(Kind.Series, series) }.padding(4.dp),
                MaterialTheme.colorScheme.primary,
            )
        }
        val narrators =
            entry.audio
                ?.takeIf { entry.playable }
                ?.narrators
                ?.joinToString()
                ?.ifEmpty { null }
        if (narrators != null) Muted(stringResource(R.string.narrated_by, narrators), Modifier.padding(4.dp), TextAlign.Center)
    }
}

@Composable
private fun Actions(
    catalog: Catalog,
    library: Library,
    entry: Entry,
    onOpen: (OpenBook) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val downloads by catalog.downloads.collectAsState()
    val spots by catalog.spots.collectAsState()
    val places by catalog.heard.collectAsState()
    val spot = spots[entry.id]
    val left = remember(spot) { catalog.timeLeft(entry.id) }
    var opens by remember { mutableStateOf(false) }
    val readable = !entry.isAudiobook && (entry.readable || entry.file != null)

    Column(Modifier.widthIn(max = 480.dp).fillMaxWidth(), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
        if (!readable && !entry.isAudiobook) Muted(stringResource(R.string.cannot_read, entry.formats.joinToString()))
        if (readable) {
            val percent = spot?.let { (it.place.totalProgression * 100).roundToInt() }
            Button({
                opens = true
                scope.launch {
                    library.open(entry)?.let(onOpen)
                    opens = false
                }
            }, BIG, enabled = !opens && downloads[entry.id] == null) {
                Icon(painterResource(R.drawable.ic_book), null, Modifier.padding(end = 10.dp).size(20.dp))
                Text(if (percent == null) stringResource(R.string.read) else stringResource(R.string.read_on, percent))
            }
        }
        if (entry.playable) {
            val length = entry.audio?.durationMs ?: 0
            val rest = places[entry.audiobookId]?.position?.takeIf { it in 1..<length }?.let { duration((length - it) / 1000) }
            val listen = { library.listen(entry) }
            val label: @Composable RowScope.() -> Unit = {
                Icon(painterResource(R.drawable.ic_audio), null, Modifier.padding(end = 10.dp).size(20.dp))
                Text(if (rest == null) stringResource(R.string.listen) else stringResource(R.string.listen_on, rest))
            }
            if (readable) FilledTonalButton(listen, BIG, content = label) else Button(listen, BIG, content = label)
        }
        val facts = listOfNotNull(spot?.device?.let { stringResource(R.string.last_read_on, it) }, left)
        if (facts.isNotEmpty()) Muted(facts.joinToString(" · "), align = TextAlign.Center)
    }
}

private val BIG = Modifier.fillMaxWidth().height(52.dp)

@Composable
private fun Downloads(
    catalog: Catalog,
    entry: Entry,
) {
    val scope = rememberCoroutineScope()
    val downloads by catalog.downloads.collectAsState()
    val hasBook = !entry.isAudiobook && (entry.readable || entry.file != null)
    if (!hasBook && !entry.playable) return
    Panel {
        Title(stringResource(R.string.on_this_phone))
        if (hasBook) {
            Download(
                stringResource(R.string.ebook),
                listOfNotNull(entry.format, size(entry.size)),
                downloads[entry.id],
                saved = entry.file != null,
                get = stringResource(R.string.download),
                onGet = { scope.launch { catalog.download(entry) } },
                onCancel = { catalog.cancelDownload(entry.id) },
                onRemove = { scope.launch { catalog.removeDownload(entry.id) } },
            )
        }
        if (entry.playable) {
            val size = size(entry.audio?.size ?: 0)
            Download(
                stringResource(R.string.audiobook),
                listOfNotNull(duration((entry.audio?.durationMs ?: 0) / 1000), size),
                downloads[entry.audioKey],
                saved = entry.audioSaved,
                get = stringResource(R.string.download_audio, size),
                onGet = { catalog.downloadAudio(entry) },
                onCancel = { catalog.cancelDownload(entry.audioKey) },
                onRemove = { scope.launch { catalog.removeAudio(entry) } },
            )
        }
    }
}

@Composable
private fun size(bytes: Long) = Formatter.formatShortFileSize(LocalContext.current, bytes)

@Composable
private fun Download(
    name: String,
    facts: List<String>,
    progress: Float?,
    saved: Boolean,
    get: String,
    onGet: () -> Unit,
    onCancel: () -> Unit,
    onRemove: () -> Unit,
) {
    Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(name)
            if (progress == null) {
                Muted(facts.joinToString(" · "))
            } else {
                LinearProgressIndicator({ progress }, Modifier.padding(top = 8.dp).fillMaxWidth())
            }
        }
        when {
            progress != null -> {
                TextButton(onCancel) { Text(stringResource(R.string.cancel)) }
            }

            saved -> {
                TextButton(onRemove) { Text(stringResource(R.string.remove_download)) }
            }

            else -> {
                FilledTonalIconButton(onGet) { Icon(painterResource(R.drawable.ic_download), get, Modifier.size(20.dp)) }
            }
        }
    }
}

@Composable
private fun About(text: String) {
    var open by remember { mutableStateOf(false) }
    var cut by remember { mutableStateOf(false) }
    Column(Modifier.widthIn(max = 640.dp).fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        Title(stringResource(R.string.about_book))
        SelectionContainer {
            Text(
                text,
                maxLines = if (open) Int.MAX_VALUE else 5,
                onTextLayout = { if (!open) cut = it.hasVisualOverflow },
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (cut) {
            TextButton({ open = !open }, contentPadding = PaddingValues(0.dp)) {
                Text(stringResource(if (open) R.string.show_less else R.string.show_more))
            }
        }
    }
}

@Composable
private fun Details(
    catalog: Catalog,
    entry: Entry,
) {
    val stats by catalog.stats.collectAsState()
    val facts =
        listOfNotNull(
            stats?.spent(entry)?.let { stringResource(R.string.your_time) to it },
            entry.year?.let { stringResource(R.string.published) to it },
            entry.publisher?.let { stringResource(R.string.publisher) to it },
            entry.formats
                .joinToString()
                .ifEmpty { null }
                ?.let { stringResource(R.string.files) to it },
        )
    if (facts.isEmpty()) return
    Panel {
        Title(stringResource(R.string.details))
        facts.forEach { (name, value) ->
            Row(Modifier.padding(top = 10.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(16.dp)) {
                Text(name, Modifier.weight(1f), MaterialTheme.colorScheme.onSurfaceVariant)
                Text(value, Modifier.weight(1.4f), textAlign = TextAlign.End)
            }
        }
    }
}

@Composable
private fun More(
    catalog: Catalog,
    entry: Entry,
    onChoose: (Long) -> Unit,
    onBrowse: (Pick) -> Unit,
) {
    val series = entry.series
    val author = entry.authors.firstOrNull()
    if (series != null) More(catalog, Pick(Kind.Series, series), R.string.more_in, onChoose, onBrowse) { it.id != entry.id }
    if (author != null) {
        More(catalog, Pick(Kind.Authors, author), R.string.more_by, onChoose, onBrowse) {
            it.id != entry.id && (series == null || it.series != series)
        }
    }
}

@Composable
private fun More(
    catalog: Catalog,
    pick: Pick,
    title: Int,
    onChoose: (Long) -> Unit,
    onBrowse: (Pick) -> Unit,
    fits: (Entry) -> Boolean,
) {
    val all by remember(pick) { catalog.books(pick) }.collectAsState(null)
    val downloads by catalog.downloads.collectAsState()
    val others = all.orEmpty().filter(fits)
    if (others.isEmpty()) return
    Strip(stringResource(title, pick.name), { onBrowse(pick) }) {
        books(others.take(MOST), downloads, onChoose, numbered = pick.kind == Kind.Series)
    }
}

private const val MOST = 12

@Composable
private fun Opinion(
    catalog: Catalog,
    entry: Entry,
) {
    val rating = entry.myRating ?: 0
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Segments(Status.entries, entry.state, { it.label }) { catalog.setStatus(entry, it.takeIf { it != entry.state }) }
        Row {
            for (star in 1..5) {
                val next =
                    if (rating == star * 2) {
                        star * 2 - 1
                    } else if (rating == star * 2 - 1) {
                        null
                    } else {
                        star * 2
                    }
                IconButton({ catalog.rate(entry, next) }) {
                    Icon(
                        painterResource(
                            when {
                                rating >= star * 2 -> R.drawable.ic_starred
                                rating == star * 2 - 1 -> R.drawable.ic_star_half
                                else -> R.drawable.ic_star
                            },
                        ),
                        pluralStringResource(R.plurals.stars, star, star),
                        tint =
                            if (rating >=
                                star * 2 - 1
                            ) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                    )
                }
            }
        }
    }
}

@Composable
private fun Deliveries(
    catalog: Catalog,
    entry: Entry,
    snackbar: SnackbarHostState,
) {
    val devices = catalog.devices
    val readers by devices.readers.collectAsState()
    val sent by devices.parcels.collectAsState()
    val all = readers?.ifEmpty { null } ?: return
    Surface(Modifier.widthIn(max = 520.dp).fillMaxWidth(), RoundedCornerShape(20.dp), MaterialTheme.colorScheme.surface) {
        Column(Modifier.padding(16.dp, 8.dp, 4.dp, 8.dp)) {
            all.zip(devices.parcels(entry, all, sent)).forEach { (reader, parcel) ->
                Delivery(devices, parcel, reader.name, snackbar)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Highlights(
    catalog: Catalog,
    entry: Entry,
) {
    val all by catalog.marks.collectAsState()
    val marks = all[entry.id]?.takeIf { entry.id > 0 } ?: return
    val reading = remember { catalog.reading(entry.id) }
    var shows by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf<String?>(null) }
    OutlinedButton({ shows = true }) { Text(pluralStringResource(R.plurals.count_marks, marks.size, marks.size)) }
    if (shows) {
        ModalBottomSheet({ shows = false }, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
            MarksList(marks, entry, reading::page, onOpen = { editing = it.id })
        }
    }
    marks.find { it.id == editing }?.let { MarkSheet(catalog, entry, it, onDismiss = { editing = null }) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Tags(
    tags: List<String>,
    onBrowse: (String) -> Unit,
) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
        tags.forEach { tag -> SuggestionChip({ onBrowse(tag) }, { Text(tag) }) }
    }
}
