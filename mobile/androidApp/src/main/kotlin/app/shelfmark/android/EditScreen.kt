package app.shelfmark.android

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Draft
import app.shelfmark.library.Editing
import app.shelfmark.library.Entry
import app.shelfmark.library.Topic
import kotlinx.coroutines.launch
import java.io.File

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EditScreen(
    catalog: Catalog,
    entry: Entry,
    onDeleted: () -> Unit,
    onBack: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val editing = remember { catalog.editing(entry) }
    var form by remember { mutableStateOf<Draft?>(null) }
    var finds by remember { mutableStateOf(false) }
    var works by remember { mutableStateOf(false) }
    var leaves by remember { mutableStateOf(false) }
    var deletes by remember { mutableStateOf(false) }
    var typed by remember { mutableStateOf(emptyMap<Topic, String>()) }
    val draft = form?.let { typed.entries.fold(it) { draft, (topic, name) -> draft.add(topic, name) } }
    val tell: (suspend () -> String?, () -> Unit) -> Unit = { work, onDone ->
        works = true
        scope.launch {
            val problem = work()
            works = false
            if (problem == null) onDone() else snackbar.showSnackbar(problem)
        }
    }
    val close = { if (draft == editing.saved) onBack() else leaves = true }

    LaunchedEffect(editing) {
        val problem = editing.open()
        form = editing.saved
        if (problem != null) snackbar.showSnackbar(problem)
    }
    if (finds && draft != null) {
        FindScreen(editing, draft, onBack = { finds = false }) {
            form = it
            typed = emptyMap()
            finds = false
        }
        return
    }
    BackHandler(onBack = close)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.edit_book)) },
                navigationIcon = {
                    IconButton(close) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.close)) }
                },
                actions = {
                    TextButton({ tell({ editing.save(draft ?: return@tell null) }, onBack) }, enabled = draft != null && !works) {
                        if (works) {
                            CircularProgressIndicator(
                                Modifier.size(18.dp),
                                strokeWidth = 2.dp,
                            )
                        } else {
                            Text(stringResource(R.string.save))
                        }
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        snackbarHost = { SnackbarHost(snackbar, Modifier.imePadding()) },
    ) { padding ->
        Column(
            Modifier
                .padding(padding)
                .imePadding()
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(24.dp, 12.dp, 24.dp, 24.dp),
            Arrangement.spacedBy(16.dp),
            Alignment.CenterHorizontally,
        ) {
            if (draft != null) {
                Picture(entry, draft) { form = it }
                FilledTonalButton({ finds = true }) { Text(stringResource(R.string.find_details)) }
                Form(editing, form ?: draft, typed, onType = { topic, text -> typed = typed + (topic to text) }) { form = it }
                Files(catalog, editing, works) { tell(it) {} }
                TextButton({ deletes = true }) { Text(stringResource(R.string.delete_book), color = MaterialTheme.colorScheme.error) }
            } else if (editing.saved == null) {
                Loading()
            }
        }
    }
    if (leaves) {
        Question(R.string.discard_hint, R.string.discard, { leaves = false }, onBack)
    }
    if (deletes) {
        Question(R.string.delete_hint, R.string.delete, { deletes = false }) { tell({ catalog.delete(entry) }, onDeleted) }
    }
}

@Composable
fun Question(
    text: Int,
    answer: Int,
    onDismiss: () -> Unit,
    onAnswer: () -> Unit,
) = AlertDialog(
    onDismissRequest = onDismiss,
    confirmButton = {
        TextButton({
            onDismiss()
            onAnswer()
        }) { Text(stringResource(answer), color = MaterialTheme.colorScheme.error) }
    },
    dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    text = { Text(stringResource(text)) },
)

@Composable
private fun Picture(
    entry: Entry,
    draft: Draft,
    onChange: (Draft) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val pick =
        rememberLauncherForActivityResult(PickVisualMedia()) { uri ->
            if (uri != null) scope.launch { context.picture(uri)?.let { onChange(draft.copy(cover = it.path)) } }
        }
    val cover = draft.cover
    val size = Modifier.width(140.dp)
    when {
        cover == null -> Cover(entry, size)
        "://" in cover -> Cover(cover, draft.title, "", entry.paint, size)
        else -> Cover(cover.ifEmpty { null }?.let(::File), draft.title, "", entry.paint, size)
    }
    Row {
        TextButton({ pick.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly)) }) { Text(stringResource(R.string.choose_picture)) }
        if (cover?.isNotEmpty() ?: draft.hasCover) {
            TextButton({ onChange(draft.copy(cover = "")) }) { Text(stringResource(R.string.remove)) }
        }
    }
}

@Composable
private fun Form(
    editing: Editing,
    draft: Draft,
    typed: Map<Topic, String>,
    onType: (Topic, String) -> Unit,
    onChange: (Draft) -> Unit,
) {
    val words = KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Next)
    val names = @Composable { topic: Topic, hint: Int ->
        Names(topic, hint, typed[topic].orEmpty(), draft, editing, { onType(topic, it) }, onChange)
    }
    Column(Modifier.widthIn(max = 640.dp).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        Field(R.string.title, draft.title, words) { onChange(draft.copy(title = it)) }
        names(Topic.Authors, R.string.add_author)
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f)) {
                var focused by remember { mutableStateOf(false) }
                Field(R.string.series, draft.series, words, Modifier.onFocusChanged { focused = it.isFocused }) {
                    onChange(draft.copy(series = it))
                }
                if (focused) Suggestions(editing.suggest(Topic.Series, draft.series, draft)) { onChange(draft.add(Topic.Series, it)) }
            }
            Field(R.string.number, draft.number, KeyboardOptions(keyboardType = KeyboardType.Decimal), Modifier.width(96.dp)) {
                onChange(draft.copy(number = it))
            }
        }
        names(Topic.Tags, R.string.add_tag)
        Field(R.string.publisher, draft.publisher, words) { onChange(draft.copy(publisher = it)) }
        Field(R.string.published, draft.published, KeyboardOptions(imeAction = ImeAction.Next)) { onChange(draft.copy(published = it)) }
        names(Topic.Languages, R.string.add_language)
        Field(R.string.isbn, draft.isbn, KeyboardOptions(autoCorrectEnabled = false)) { onChange(draft.withIsbn(it)) }
        OutlinedTextField(
            draft.about,
            { onChange(draft.copy(about = it)) },
            Modifier.fillMaxWidth(),
            label = { Text(stringResource(R.string.description)) },
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
            minLines = 4,
        )
    }
}

@Composable
fun Field(
    label: Int,
    value: String,
    options: KeyboardOptions,
    modifier: Modifier = Modifier,
    onChange: (String) -> Unit,
) = OutlinedTextField(
    value,
    onChange,
    modifier.fillMaxWidth(),
    label = { Text(stringResource(label)) },
    keyboardOptions = options,
    singleLine = true,
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Names(
    topic: Topic,
    hint: Int,
    typed: String,
    draft: Draft,
    editing: Editing,
    onType: (String) -> Unit,
    onChange: (Draft) -> Unit,
) = Column {
    val add = { name: String ->
        onType("")
        onChange(draft.add(topic, name))
    }
    OutlinedTextField(
        typed,
        { if (it.endsWith(',')) add(it.dropLast(1)) else onType(it) },
        Modifier.fillMaxWidth(),
        label = { Text(topic.label) },
        placeholder = { Text(stringResource(hint)) },
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions { add(typed) },
        singleLine = true,
    )
    Suggestions(editing.suggest(topic, typed, draft), add)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        draft.names(topic).forEach { name ->
            InputChip(
                selected = false,
                onClick = { onChange(draft.remove(topic, name)) },
                label = { Text(name) },
                trailingIcon = { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.remove), Modifier.size(16.dp)) },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Suggestions(
    names: List<String>,
    onPick: (String) -> Unit,
) = FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    names.forEach { name -> SuggestionChip({ onPick(name) }, { Text(name) }) }
}

@Composable
private fun Files(
    catalog: Catalog,
    editing: Editing,
    works: Boolean,
    onWork: (suspend () -> String?) -> Unit,
) {
    val context = LocalContext.current
    val entry by remember { catalog.entry(editing.entry.id) }.collectAsState(editing.entry)
    var removes by remember { mutableStateOf<String?>(null) }
    val add =
        rememberLauncherForActivityResult(OpenDocument()) { uri ->
            if (uri != null) onWork { editing.add(context.upload(uri)) }
        }
    val formats = entry?.formats.orEmpty()
    Column(Modifier.widthIn(max = 640.dp).fillMaxWidth()) {
        Text(stringResource(R.string.files), style = MaterialTheme.typography.titleSmall)
        formats.forEach { format ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(format, Modifier.weight(1f))
                if (formats.size > 1) {
                    TextButton({ removes = format }, enabled = !works) { Text(stringResource(R.string.remove)) }
                }
            }
        }
        TextButton({
            add.launch(arrayOf("*/*"))
        }, enabled = !works, contentPadding = PaddingValues(0.dp)) { Text(stringResource(R.string.add_file)) }
    }
    removes?.let { format ->
        Question(R.string.remove_file_hint, R.string.remove, { removes = null }) { onWork { editing.remove(format) } }
    }
}
