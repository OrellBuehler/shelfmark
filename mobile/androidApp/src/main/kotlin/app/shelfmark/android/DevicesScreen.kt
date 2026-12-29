package app.shelfmark.android

import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Delivery
import app.shelfmark.library.DeviceFile
import app.shelfmark.library.Devices
import app.shelfmark.library.EReader
import app.shelfmark.library.Parcel
import app.shelfmark.library.Problem
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

@Composable
private fun rememberChange(
    snackbar: SnackbarHostState,
    scope: CoroutineScope = rememberCoroutineScope(),
): (suspend () -> Problem?) -> Unit {
    val resources = LocalResources.current
    return { change -> scope.launch { change()?.let { snackbar.showSnackbar(resources.getString(it.text)) } } }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DevicesScreen(
    catalog: Catalog,
    onFiles: (String) -> Unit,
    onSent: (String) -> Unit,
    onSignIn: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val devices = catalog.devices
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val readers by devices.readers.collectAsState()
    val parcels by devices.parcels.collectAsState()
    val account by catalog.account.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<Problem?>(null) }
    val background = MaterialTheme.colorScheme.background

    LaunchedEffect(devices) { problem = devices.refresh() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.devices), fontWeight = FontWeight.Bold) },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        bottomBar = bar,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                refreshing = true
                scope.launch {
                    problem = devices.refresh()
                    refreshing = false
                }
            },
            modifier = Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
        ) {
            LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(16.dp, 0.dp, 16.dp, 16.dp + padding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(14.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                if (problem != null || account?.signedIn == false) item { Notice(problem, account, onSignIn) }
                items(readers.orEmpty(), { it.target }) { reader ->
                    Reader(
                        devices,
                        reader,
                        parcels.filter { it.target == reader.target },
                        snackbar,
                        { onFiles(reader.target) },
                        { onSent(reader.target) },
                    )
                }
                if (readers == null && problem == null) item { Loading() }
                if (readers?.isEmpty() == true) item { Remark(stringResource(R.string.no_devices)) }
            }
        }
    }
}

@Composable
fun Remark(text: String) =
    Text(
        text,
        Modifier.fillMaxWidth().padding(24.dp, 48.dp),
        MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
    )

@Composable
fun Muted(
    text: String,
    modifier: Modifier = Modifier,
    align: TextAlign? = null,
) = Text(text, modifier, MaterialTheme.colorScheme.onSurfaceVariant, textAlign = align, style = MaterialTheme.typography.bodySmall)

@Composable
private fun Reader(
    devices: Devices,
    reader: EReader,
    parcels: List<Parcel>,
    snackbar: SnackbarHostState,
    onFiles: () -> Unit,
    onSent: () -> Unit,
) {
    val change = rememberChange(snackbar)
    val open = parcels.filter { it.state != Delivery.There && it.state != Delivery.Gone }
    Surface(Modifier.widthIn(max = 560.dp).fillMaxWidth(), RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surface) {
        Column(Modifier.padding(16.dp, 16.dp, 16.dp, 8.dp)) {
            Text(
                reader.name,
                Modifier.semantics { heading() },
                fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.titleMedium,
            )
            val seen = reader.lastSeen?.let { DateUtils.getRelativeTimeSpanString(it).toString() }
            Muted(
                when {
                    reader.isEmail -> stringResource(R.string.email_to)
                    seen != null -> stringResource(R.string.last_connected, seen)
                    else -> stringResource(R.string.never_connected)
                },
                Modifier.padding(bottom = 8.dp),
            )
            reader.facts.forEach { fact ->
                Row(Modifier.fillMaxWidth().padding(vertical = 3.dp), Arrangement.spacedBy(16.dp)) {
                    Text(fact.name, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                    Text(fact.value, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
            }
            Setting(stringResource(R.string.sends), reader.sends.takeIf { reader.auto }, reader.auto) {
                change { devices.setAuto(reader, it) }
            }
            if (reader.removesFinished) {
                val hint = stringResource(R.string.removes_finished_hint)
                Setting(stringResource(R.string.removes_finished), hint, reader.removeFinished) {
                    change { devices.setRemoveFinished(reader, it) }
                }
            }
            reader.files?.let { More(pluralStringResource(R.plurals.files_on_it, it, it), onFiles) }
            open.forEach { Delivery(devices, it, it.title, snackbar) }
            if (open.size < parcels.size) More(pluralStringResource(R.plurals.sent_books, parcels.size, parcels.size), onSent)
        }
    }
}

@Composable
private fun More(
    text: String,
    onClick: () -> Unit,
) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, Modifier.weight(1f))
        Icon(painterResource(R.drawable.ic_next), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
fun Setting(
    name: String,
    hint: String?,
    on: Boolean,
    onChange: (Boolean) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).padding(vertical = 8.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(name)
            if (hint != null) Muted(hint)
        }
        Switch(on, null)
    }
}

@Composable
fun Delivery(
    devices: Devices,
    parcel: Parcel,
    name: String,
    snackbar: SnackbarHostState,
    byline: String = "",
    scope: CoroutineScope = rememberCoroutineScope(),
) {
    val change = rememberChange(snackbar, scope)
    var moves by remember(parcel) { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(name, overflow = TextOverflow.Ellipsis, maxLines = 1)
            if (byline.isNotEmpty()) {
                Text(
                    byline,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 1,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            Text(
                parcel.text,
                color =
                    if (parcel.state == Delivery.Failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        TextButton({
            moves = true
            change { devices.move(parcel).also { moves = false } }
        }, enabled = !moves) { Text(parcel.state.label) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SentScreen(
    catalog: Catalog,
    target: String,
    onBack: () -> Unit,
) {
    val devices = catalog.devices
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val parcels by devices.parcels.collectAsState()
    var search by rememberSaveable { mutableStateOf("") }
    val shown = remember(parcels, target, search) { devices.sent(target, search, parcels) }
    val background = MaterialTheme.colorScheme.background

    Scaffold(
        topBar = {
            TopAppBar(
                title = { SearchField(search, stringResource(R.string.search_sent)) { search = it } },
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        LazyColumn(
            Modifier.padding(padding).imePadding().fillMaxSize(),
            contentPadding = PaddingValues(16.dp, 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(shown, { it.bookId }) { Delivery(devices, it, it.title, snackbar, it.byline, scope) }
            if (shown.isEmpty()) item { Remark(stringResource(if (search.isEmpty()) R.string.no_sent else R.string.nothing_found)) }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FilesScreen(
    catalog: Catalog,
    target: String,
    onBack: () -> Unit,
) {
    val devices = catalog.devices
    val snackbar = remember { SnackbarHostState() }
    val change = rememberChange(snackbar)
    val folder by devices.folder.collectAsState()
    var search by rememberSaveable { mutableStateOf("") }
    var unknown by rememberSaveable { mutableStateOf(false) }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    var asks by remember { mutableStateOf<List<DeviceFile>?>(null) }
    val shown = remember(folder, search, unknown) { folder?.takeIf { it.target == target }?.find(search, unknown) }
    val chosen = shown.orEmpty().filter { it.path in picked }
    val background = MaterialTheme.colorScheme.background
    val move = { files: List<DeviceFile>, on: Boolean ->
        picked = picked - files.map { it.path }.toSet()
        change { devices.setRemoving(target, files, on) }
    }

    LaunchedEffect(target) { change { devices.open(target) } }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { SearchField(search, stringResource(R.string.search)) { search = it } },
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        bottomBar = {
            val (leaving, staying) = chosen.partition { it.removing }
            if (chosen.isNotEmpty()) {
                Surface(color = MaterialTheme.colorScheme.surface) {
                    Row(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp, 8.dp), Arrangement.spacedBy(8.dp, Alignment.End)) {
                        if (leaving.isNotEmpty()) {
                            OutlinedButton({ move(leaving, false) }) { Text("${stringResource(R.string.keep)} (${leaving.size})") }
                        }
                        if (staying.isNotEmpty()) {
                            Button({ asks = staying }) { Text("${stringResource(R.string.remove)} (${staying.size})") }
                        }
                    }
                }
            }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        LazyColumn(Modifier.padding(padding).imePadding().fillMaxSize()) {
            item {
                Box(Modifier.padding(horizontal = 16.dp)) {
                    FilterChip(unknown, { unknown = !unknown }, { Text(stringResource(R.string.unknown_files)) })
                }
            }
            if (folder?.isCut == true) item { Muted(stringResource(R.string.cut_list), Modifier.padding(16.dp, 8.dp)) }
            items(shown.orEmpty(), { it.path }) { file ->
                val on = file.path in picked
                FileRow(file, on) { picked = if (on) picked - file.path else picked + file.path }
            }
            when {
                shown?.isEmpty() == true ->
                    item {
                        Remark(
                            stringResource(if (search.isEmpty()) R.string.no_files else R.string.nothing_found),
                        )
                    }
                shown == null && folder?.problem == null -> item { Loading() }
            }
        }
    }
    asks?.let { files ->
        val (title, text) = devices.removal(files)
        AlertDialog(
            onDismissRequest = { asks = null },
            confirmButton = {
                TextButton({
                    asks = null
                    move(files, true)
                }) { Text(stringResource(R.string.remove)) }
            },
            dismissButton = { TextButton({ asks = null }) { Text(stringResource(R.string.cancel)) } },
            title = { Text(title) },
            text = { Text(text) },
        )
    }
}

@Composable
private fun FileRow(
    file: DeviceFile,
    picked: Boolean,
    onPick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().toggleable(picked, role = Role.Checkbox) { onPick() }.padding(16.dp, 10.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Checkbox(picked, null)
        Column(Modifier.weight(1f)) {
            Text(file.name, overflow = TextOverflow.Ellipsis, maxLines = 1)
            Text(
                file.facts,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                overflow = TextOverflow.MiddleEllipsis,
                maxLines = 1,
                style = MaterialTheme.typography.bodySmall,
            )
            Text(
                file.state,
                color = if (file.removing) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                overflow = TextOverflow.Ellipsis,
                maxLines = 1,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}
