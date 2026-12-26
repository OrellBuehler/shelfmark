package app.shelfmark.android

import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.shelfmark.library.AudioFolder
import app.shelfmark.library.AudioFolders

@Composable
fun AudioFoldersScreen(
    folders: AudioFolders,
    onBack: () -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    val change = rememberTelling(snackbar)
    val all by folders.all.collectAsState()
    val issues by folders.issues.collectAsState()
    val scanning by folders.scanning.stage.collectAsState()
    var adding by remember { mutableStateOf(false) }
    var use by remember { mutableStateOf<(suspend (String) -> String?)?>(null) }
    var removes by remember { mutableStateOf<AudioFolder?>(null) }
    var forgets by remember { mutableStateOf<AudioFolder?>(null) }

    use?.let { act ->
        DirectoryScreen(folders, onBack = { use = null }) {
            use = null
            change { act(it) }
        }
        return
    }
    SettingsPage(
        stringResource(R.string.audio_folders),
        snackbar,
        onBack,
        load = folders::load,
        loaded = all != null,
        actions = {
            IconButton({ adding = true }, enabled = scanning == null) {
                Icon(painterResource(R.drawable.ic_add), stringResource(R.string.add_folder))
            }
            DropdownMenu(adding, onDismissRequest = { adding = false }) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.use_folder)) },
                    onClick = {
                        adding = false
                        use = { folders.add(it) }
                    },
                )
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.folder_in_library)) },
                    onClick = {
                        adding = false
                        change { folders.add(null) }
                    },
                    enabled = all.orEmpty().none { it.inLibrary },
                )
            }
        },
    ) {
        if (all?.isEmpty() == true) item { Remark(stringResource(R.string.no_folders)) }
        if (all?.isNotEmpty() == true) {
            item {
                Block {
                    Doing(folders.scanning)
                    if (scanning == null) OutlinedButton({ folders.scan(null) }) { Text(stringResource(R.string.scan_all)) }
                    if (issues > 0) Muted(pluralStringResource(R.plurals.issues, issues, issues), Modifier.padding(top = 8.dp))
                }
            }
        }
        items(all.orEmpty(), { it.id }) { folder ->
            FolderBlock(
                folder,
                idle = scanning == null,
                onScan = { folders.scan(folder) },
                onLocate = { use = { folders.locate(folder, it) } },
                onForget = { forgets = folder },
                onRemove = { removes = folder },
                onEnabled = { change { folders.setEnabled(folder, it) } },
                onManaged = { change { folders.setManaged(folder, it) } },
            )
        }
    }
    removes?.let { folder ->
        Confirm(folder.removal, stringResource(R.string.remove), { change { folders.remove(folder) } }) { removes = null }
    }
    forgets?.let { folder ->
        Confirm(folder.forgetting, stringResource(R.string.forget), { change { folders.forgetMissing(folder) } }) { forgets = null }
    }
}

@Composable
private fun FolderBlock(
    folder: AudioFolder,
    idle: Boolean,
    onScan: () -> Unit,
    onLocate: () -> Unit,
    onForget: () -> Unit,
    onRemove: () -> Unit,
    onEnabled: (Boolean) -> Unit,
    onManaged: (Boolean) -> Unit,
) = Block {
    Heading(folder.name)
    Muted(if (folder.inLibrary) stringResource(R.string.inside_library, folder.path) else folder.path)
    Muted(folder.facts)
    val scanned = folder.scanned?.let { DateUtils.getRelativeTimeSpanString(it).toString() }
    Muted(if (scanned == null) stringResource(R.string.never_scanned) else stringResource(R.string.scanned, scanned))
    if (folder.scanFailed) {
        Text(stringResource(R.string.scan_failed), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
    }
    if (!folder.available) {
        Text(stringResource(R.string.folder_unavailable), Modifier.padding(vertical = 8.dp))
        Button(onLocate, enabled = idle) { Text(stringResource(R.string.choose_folder)) }
    }
    Setting(stringResource(R.string.include), null, folder.enabled, onEnabled)
    Setting(stringResource(R.string.managed), stringResource(R.string.managed_hint), folder.managed, onManaged)
    Row(Modifier.fillMaxWidth(), Arrangement.End) {
        if (folder.missing > 0) TextButton(onForget, enabled = idle) { Text(stringResource(R.string.forget_missing)) }
        TextButton(onScan, enabled = idle && folder.enabled && folder.available) { Text(stringResource(R.string.scan)) }
        TextButton(onRemove, enabled = idle) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
    }
}

@Composable
private fun DirectoryScreen(
    folders: AudioFolders,
    onBack: () -> Unit,
    onUse: (String) -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    val change = rememberTelling(snackbar)
    val directory by folders.directory.collectAsState()

    BackHandler(onBack = onBack)
    SettingsPage(
        stringResource(R.string.choose_folder),
        snackbar,
        onBack,
        load = { folders.browse(null) },
        loaded = directory != null,
    ) {
        val here = directory ?: return@SettingsPage
        if (here.path.isNotEmpty()) {
            item {
                Block {
                    Text(here.path)
                    Button({ onUse(here.path) }, Modifier.padding(top = 8.dp)) { Text(stringResource(R.string.use_this_folder)) }
                }
            }
        }
        item {
            Block {
                here.parent?.let { parent -> Way(stringResource(R.string.folder_above)) { change { folders.browse(parent) } } }
                here.dirs.forEach { place -> Way(place.name) { change { folders.browse(place.path) } } }
                if (here.dirs.isEmpty()) Muted(stringResource(R.string.no_folders_inside))
            }
        }
    }
}
