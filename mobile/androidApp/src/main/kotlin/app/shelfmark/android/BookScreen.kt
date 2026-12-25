package app.shelfmark.android

import android.text.format.Formatter
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SheetValue
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Kind
import app.shelfmark.library.Pick
import app.shelfmark.library.Status
import app.shelfmark.library.duration
import app.shelfmark.reader.Book
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BookScreen(
    catalog: Catalog,
    library: Library,
    id: Long,
    onOpen: (OpenBook) -> Unit,
    onBrowse: (Pick) -> Unit,
    onEdit: () -> Unit,
    onBack: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val account by catalog.account.collectAsState()
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(id) { catalog.sync() }
    val found by remember(id) { catalog.entry(id) }.collectAsState(null)
    val browse = { kind: Kind, name: String -> onBrowse(Pick(kind, name)) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {},
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
                },
                actions = {
                    if (account?.isAdmin == true && found?.isAudiobook == false) {
                        IconButton(onEdit) { Icon(painterResource(R.drawable.ic_edit), stringResource(R.string.edit)) }
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        bottomBar = bar,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        val entry = found ?: return@Scaffold
        val about by remember(id) { catalog.about(id) }.collectAsState("")
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(padding)
                .padding(24.dp, 12.dp, 24.dp, 24.dp),
            Arrangement.spacedBy(16.dp),
            Alignment.CenterHorizontally,
        ) {
            Cover(entry, Modifier.width(200.dp).shadow(12.dp, RoundedCornerShape(8.dp)), width = 800)
            Heading(entry, browse)
            if (!entry.isAudiobook) Actions(catalog, library, entry, snackbar, onOpen)
            if (entry.playable) Listening(catalog, library, entry)
            Opinion(catalog, entry)
            if (!entry.isAudiobook) Deliveries(catalog, entry, snackbar)
            Highlights(catalog, entry)
            Tags(entry.tags) { browse(Kind.Tags, it) }
            SelectionContainer(Modifier.widthIn(max = 640.dp).fillMaxWidth()) { Text(about) }
        }
    }
}

@Composable
private fun Heading(
    entry: Entry,
    onBrowse: (Kind, String) -> Unit,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val size = Formatter.formatShortFileSize(LocalContext.current, entry.size)
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(entry.title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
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
        Text(
            listOfNotNull(entry.year, entry.publisher, entry.formats.joinToString().ifEmpty { null }, size).joinToString(" · "),
            Modifier.padding(top = 4.dp),
            muted,
            style = MaterialTheme.typography.bodySmall,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun Actions(
    catalog: Catalog,
    library: Library,
    entry: Entry,
    snackbar: SnackbarHostState,
    onOpen: (OpenBook) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val downloads by catalog.downloads.collectAsState()
    val cannotOpen = stringResource(R.string.cannot_open)
    val progress = downloads[entry.id]
    val spots by catalog.spots.collectAsState()
    val spot = spots[entry.id]
    var opens by remember { mutableStateOf(false) }

    val read: () -> Unit = {
        opens = true
        scope.launch {
            val file = entry.file ?: catalog.download(entry)
            val open = file?.let { library.open(Book(entry.id, entry.title, it)) }
            opens = false
            if (open != null) {
                onOpen(open)
            } else if (file != null) {
                snackbar.showSnackbar(cannotOpen)
            }
        }
    }

    val wide = Modifier.widthIn(max = 480.dp).fillMaxWidth()
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        when {
            !entry.readable && entry.file == null -> {
                Text(
                    stringResource(R.string.cannot_read, entry.formats.joinToString()),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }

            progress != null -> {
                LinearProgressIndicator({ progress }, wide.padding(vertical = 22.dp))
                TextButton({ catalog.cancelDownload(entry.id) }) { Text(stringResource(R.string.cancel)) }
            }

            else -> {
                Button(read, wide, enabled = !opens) {
                    val percent = spot?.let { (it.place.totalProgression * 100).roundToInt() }
                    Text(if (percent == null) stringResource(R.string.read) else stringResource(R.string.read_on, percent))
                }
                spot?.device?.let {
                    Text(
                        stringResource(R.string.last_read_on, it),
                        Modifier.padding(top = 4.dp),
                        MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (entry.file == null) {
                    TextButton({ scope.launch { catalog.download(entry) } }) { Text(stringResource(R.string.download)) }
                } else {
                    TextButton({ scope.launch { catalog.removeDownload(entry.id) } }) { Text(stringResource(R.string.remove_download)) }
                }
            }
        }
    }
}

@Composable
private fun Listening(
    catalog: Catalog,
    library: Library,
    entry: Entry,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val scope = rememberCoroutineScope()
    val downloads by catalog.downloads.collectAsState()
    val places by catalog.heard.collectAsState()
    val progress = downloads[entry.audioKey]
    val audio = entry.audio
    val heard = places[entry.audiobookId]?.takeIf { it.position > 0 }
    val length = audio?.durationMs ?: 0
    val left = heard?.takeIf { length > it.position }?.let { duration((length - it.position) / 1000) }
    val label = if (left == null) stringResource(R.string.listen) else stringResource(R.string.listen_on, left)
    val wide = Modifier.widthIn(max = 480.dp).fillMaxWidth()
    val listen = { library.listen(entry) }
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        if (entry.isAudiobook) Button(listen, wide) { Text(label) } else OutlinedButton(listen, wide) { Text(label) }
        val narrators = audio?.narrators?.joinToString()?.ifEmpty { null }
        Text(
            listOfNotNull(narrators?.let { stringResource(R.string.narrated_by, it) }, duration(length / 1000)).joinToString(" · "),
            Modifier.padding(top = 4.dp),
            muted,
            style = MaterialTheme.typography.bodySmall,
            textAlign = TextAlign.Center,
        )
        if (progress != null) {
            LinearProgressIndicator({ progress }, wide.padding(vertical = 12.dp))
            TextButton({ catalog.cancelDownload(entry.audioKey) }) { Text(stringResource(R.string.cancel)) }
        } else if (entry.audioSaved) {
            TextButton({ scope.launch { catalog.removeAudio(entry) } }) { Text(stringResource(R.string.remove_download)) }
        } else {
            val size = Formatter.formatShortFileSize(LocalContext.current, audio?.size ?: 0)
            TextButton({ catalog.downloadAudio(entry) }) { Text(stringResource(R.string.download_audio, size)) }
        }
    }
}

@Composable
private fun Opinion(
    catalog: Catalog,
    entry: Entry,
) {
    val rating = entry.myRating ?: 0
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        SingleChoiceSegmentedButtonRow(Modifier.widthIn(max = 480.dp).fillMaxWidth()) {
            Status.entries.forEachIndexed { index, status ->
                val chosen = status == entry.state
                SegmentedButton(
                    selected = chosen,
                    onClick = { catalog.setStatus(entry, status.takeIf { !chosen }) },
                    shape = SegmentedButtonDefaults.itemShape(index, Status.entries.size),
                    contentPadding = PaddingValues(horizontal = 6.dp),
                    icon = {},
                ) { Text(status.label, maxLines = 1, style = MaterialTheme.typography.bodyMedium) }
            }
        }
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
    Surface(Modifier.widthIn(max = 480.dp).fillMaxWidth(), RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surface) {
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
