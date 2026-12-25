package app.shelfmark.android

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Difference
import app.shelfmark.library.Draft
import app.shelfmark.library.Editing
import app.shelfmark.library.Match
import app.shelfmark.library.Topic

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FindScreen(
    editing: Editing,
    draft: Draft,
    onBack: () -> Unit,
    onTake: (Draft) -> Unit,
) {
    var match by remember { mutableStateOf<Match?>(null) }
    val back = { if (match == null) onBack() else match = null }
    val chosen = match
    var taken by remember { mutableStateOf(emptyList<Difference>()) }
    BackHandler(onBack = back)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.find_details), maxLines = 1) },
                navigationIcon = {
                    IconButton(back) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        bottomBar = {
            if (chosen != null) {
                val count = taken.size
                Button(
                    { onTake(draft.take(chosen, taken)) },
                    Modifier.navigationBarsPadding().padding(24.dp, 8.dp).fillMaxWidth(),
                    enabled = count > 0,
                ) { Text(pluralStringResource(R.plurals.use_details, count, count)) }
            }
        },
    ) { padding ->
        if (chosen == null) {
            Matches(editing, draft, Modifier.padding(padding)) { found ->
                taken = draft.compare(found).filter { it.suggested }
                match = found
            }
        } else {
            val found = remember(chosen) { draft.compare(chosen) }
            LazyColumn(Modifier.padding(padding).fillMaxSize(), contentPadding = PaddingValues(12.dp, 0.dp, 24.dp, 24.dp)) {
                items(found, { it.topic }) { difference ->
                    val takes = difference in taken
                    Offer(difference, chosen, takes) { taken = if (takes) taken - difference else taken + difference }
                }
                if (found.isEmpty()) item { Hint(R.string.nothing_new) }
            }
        }
    }
}

@Composable
private fun Matches(
    editing: Editing,
    draft: Draft,
    modifier: Modifier,
    onChoose: (Match) -> Unit,
) {
    var title by remember { mutableStateOf(draft.title) }
    var authors by remember { mutableStateOf(draft.authors.joinToString()) }
    var isbn by remember { mutableStateOf(draft.isbn) }
    var search by remember { mutableIntStateOf(if (editing.matches.value == null) 1 else 0) }
    var problem by remember { mutableStateOf<String?>(null) }
    val matches by editing.matches.collectAsState()
    LaunchedEffect(search) {
        if (search > 0) problem = editing.find(title, authors, isbn)
    }
    LazyColumn(modifier.imePadding().fillMaxSize(), contentPadding = PaddingValues(24.dp, 0.dp, 24.dp, 24.dp)) {
        item {
            Column(Modifier.padding(bottom = 12.dp), Arrangement.spacedBy(8.dp)) {
                Field(R.string.title, title, KeyboardOptions.Default) { title = it }
                Field(R.string.authors, authors, KeyboardOptions.Default) { authors = it }
                Field(R.string.isbn, isbn, KeyboardOptions(autoCorrectEnabled = false)) { isbn = it }
                FilledTonalButton({ search++ }, Modifier.fillMaxWidth(), enabled = title.isNotBlank() || isbn.isNotBlank()) {
                    Text(stringResource(R.string.search))
                }
            }
        }
        items(matches.orEmpty()) { match ->
            Row(
                Modifier.fillMaxWidth().clickable { onChoose(match) }.padding(vertical = 8.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Cover(match, Modifier.width(52.dp))
                Column(Modifier.weight(1f)) {
                    Text(match.title, overflow = TextOverflow.Ellipsis, maxLines = 2, style = MaterialTheme.typography.titleSmall)
                    Text(match.byline, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.bodySmall)
                    Text(
                        match.detail,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        overflow = TextOverflow.Ellipsis,
                        maxLines = 1,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
        val told = problem
        if (told != null) {
            item { Text(told, Modifier.padding(vertical = 24.dp), MaterialTheme.colorScheme.error) }
        } else if (matches == null) {
            item { Loading() }
        } else if (matches?.isEmpty() == true) {
            item { Hint(R.string.no_hits) }
        }
    }
}

@Composable
private fun Hint(text: Int) =
    Text(
        stringResource(text),
        Modifier.padding(vertical = 48.dp).fillMaxWidth(),
        MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
    )

@Composable
private fun Offer(
    difference: Difference,
    match: Match,
    takes: Boolean,
    onTake: () -> Unit,
) {
    val long = difference.topic == Topic.About
    Row(Modifier.fillMaxWidth().clickable(onClick = onTake).padding(vertical = 6.dp)) {
        Checkbox(takes, { onTake() })
        Column(Modifier.weight(1f).padding(top = 12.dp), Arrangement.spacedBy(2.dp)) {
            Text(
                difference.topic.label,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.labelMedium,
            )
            if (difference.topic == Topic.Cover) {
                Cover(match, Modifier.padding(top = 4.dp).width(80.dp))
            } else {
                Text(difference.after, overflow = TextOverflow.Ellipsis, maxLines = if (long) 6 else 3)
                if (difference.before.isNotEmpty()) {
                    Text(
                        stringResource(R.string.until_now, difference.before),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        overflow = TextOverflow.Ellipsis,
                        maxLines = 2,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }
}
