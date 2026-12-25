package app.shelfmark.android

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Vocable

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WordsScreen(
    catalog: Catalog,
    onChoose: (Long) -> Unit,
    onBack: () -> Unit,
) {
    val words by catalog.words.collectAsState()
    val due = remember(words) { catalog.due() }
    var cards by remember { mutableStateOf<List<Vocable>?>(null) }
    var at by remember { mutableIntStateOf(0) }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    val card = cards?.getOrNull(at)
    val leave = { cards = null }
    val background = MaterialTheme.colorScheme.background

    BackHandler(card != null, leave)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(if (card == null) R.string.words else R.string.practice)) },
                navigationIcon = {
                    IconButton(if (card == null) onBack else leave) {
                        Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back))
                    }
                },
                actions = {
                    val all = cards
                    if (card != null && all != null) {
                        Text(
                            stringResource(R.string.practice_at, at + 1, all.size),
                            Modifier.padding(horizontal = 16.dp),
                            MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
    ) { padding ->
        if (card != null) {
            Card(card, card.book?.let(catalog::find), Modifier.padding(padding)) { known ->
                catalog.answer(card, known)
                at++
            }
            return@Scaffold
        }
        LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp, padding.calculateTopPadding(), 16.dp, 16.dp + padding.calculateBottomPadding()),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            item {
                if (due.isEmpty()) {
                    Text(
                        stringResource(if (words.isEmpty()) R.string.no_words else R.string.practised),
                        Modifier.padding(vertical = 16.dp),
                        MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                } else {
                    Button({
                        cards = due
                        at = 0
                    }, Modifier.padding(vertical = 8.dp)) { Text(pluralStringResource(R.plurals.practise, due.size, due.size)) }
                }
            }
            items(words, { it.word }) { word ->
                WordRow(
                    word = word,
                    entry = word.book?.let(catalog::find),
                    open = word.word == open,
                    onOpen = { open = word.word.takeIf { it != open } },
                    onChoose = onChoose,
                    onRemove = { catalog.remove(word) },
                )
            }
        }
    }
}

@Composable
private fun Sentence(
    word: Vocable,
    modifier: Modifier = Modifier,
) = Text(
    buildAnnotatedString {
        append(word.around.before)
        withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(word.word) }
        append(word.around.after)
    },
    modifier,
    fontFamily = FontFamily.Serif,
    maxLines = 4,
    overflow = TextOverflow.Ellipsis,
)

@Composable
private fun Source(entry: Entry?) {
    if (entry == null) return
    Text(
        entry.title,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.bodySmall,
    )
}

@Composable
private fun WordRow(
    word: Vocable,
    entry: Entry?,
    open: Boolean,
    onOpen: () -> Unit,
    onChoose: (Long) -> Unit,
    onRemove: () -> Unit,
) {
    val context = LocalContext.current
    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .clickable(onClick = onOpen)
            .padding(vertical = 10.dp),
        Arrangement.spacedBy(4.dp),
    ) {
        Text(word.word, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)
        if (word.before.isNotBlank() || word.after.isNotBlank()) Sentence(word)
        Source(entry)
        if (open) {
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                TextButton({ context.lookUp(word.word, entry?.languages.orEmpty()) }) { Text(stringResource(R.string.look_up)) }
                if (entry != null) TextButton({ onChoose(entry.id) }) { Text(stringResource(R.string.open_book)) }
                TextButton(onRemove) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
            }
        }
    }
}

@Composable
private fun Card(
    word: Vocable,
    entry: Entry?,
    modifier: Modifier,
    onAnswer: (Boolean) -> Unit,
) {
    val context = LocalContext.current
    Column(modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()),
            Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
            Alignment.CenterHorizontally,
        ) {
            Text(word.word, textAlign = TextAlign.Center, style = MaterialTheme.typography.displaySmall)
            if (word.before.isNotBlank() || word.after.isNotBlank()) Sentence(word)
            Source(entry)
            TextButton({ context.lookUp(word.word, entry?.languages.orEmpty()) }) { Text(stringResource(R.string.look_up)) }
        }
        Row(Modifier.widthIn(max = 560.dp).fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
            OutlinedButton({ onAnswer(false) }, Modifier.weight(1f)) { Text(stringResource(R.string.forgot)) }
            Button({ onAnswer(true) }, Modifier.weight(1f)) { Text(stringResource(R.string.got_it)) }
        }
    }
}
