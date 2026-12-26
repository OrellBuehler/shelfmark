package app.shelfmark.android

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SheetValue
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Account
import app.shelfmark.library.Catalog
import app.shelfmark.library.Discover
import app.shelfmark.library.Hits
import app.shelfmark.library.Idea
import app.shelfmark.library.Problem
import app.shelfmark.library.Scope
import app.shelfmark.library.Tip
import app.shelfmark.library.Wish
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

private enum class Part(
    val label: Int,
) {
    ForYou(R.string.for_you),
    Popular(R.string.popular),
    Wishlist(R.string.wishlist),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DiscoverScreen(
    catalog: Catalog,
    onChoose: (Long) -> Unit,
    onSignIn: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val discover = catalog.discover
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val snackbar = remember { SnackbarHostState() }
    val ideas by discover.ideas.collectAsState()
    val wishes by discover.wishes.collectAsState()
    val hits by discover.found.collectAsState()
    val account by catalog.account.collectAsState()
    var part by rememberSaveable { mutableStateOf(Part.ForYou) }
    var search by rememberSaveable { mutableStateOf(hits?.search.orEmpty()) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    var whole by rememberSaveable { mutableStateOf<String?>(null) }
    var type by rememberSaveable { mutableStateOf(Scope.All) }
    var refreshing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<Problem?>(null) }
    val background = MaterialTheme.colorScheme.background
    val run = { text: String -> scope.launch { discover.search(text) } }
    val clear = {
        search = ""
        focus.clearFocus()
        run("")
    }

    LaunchedEffect(discover) { if (ideas == null) problem = discover.refresh() }
    LaunchedEffect(hits?.search) { hits?.let { search = it.search } }
    BackHandler(hits != null || whole != null) { if (hits != null) clear() else whole = null }

    Scaffold(
        topBar = {
            Column {
                TopAppBar(
                    title = {
                        SearchField(search, stringResource(R.string.search_catalog), onSearch = {
                            focus.clearFocus()
                            run(search)
                        }) {
                            search = it
                            if (it.isEmpty()) clear()
                        }
                    },
                    actions = { Countries(discover, onChoose = { scope.launch { problem = discover.choose(it) } }) },
                    colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
                )
                val open = ideas?.find { it.id == whole }
                if (hits == null && open != null) {
                    Row(Modifier.padding(end = MARGIN), verticalAlignment = Alignment.CenterVertically) {
                        IconButton({ whole = null }) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                        Title(open.title, hint = open.reason)
                    }
                } else if (hits == null) {
                    PrimaryTabRow(part.ordinal, containerColor = background) {
                        Part.entries.forEach { Tab(it == part, onClick = { part = it }, text = { Short(stringResource(it.label)) }) }
                    }
                }
            }
        },
        bottomBar = bar,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                refreshing = true
                scope.launch {
                    problem = discover.refresh()
                    hits?.let { discover.search(it.search) }
                    refreshing = false
                }
            },
            modifier = Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
        ) {
            val bottom = padding.calculateBottomPadding()
            val notice: (@Composable () -> Unit)? =
                if (problem == null && account?.signedIn != false) null else ({ Notice(problem, account, onSignIn) })
            val found = hits
            val open = ideas?.find { it.id == whole }
            val types: @Composable () -> Unit = { Segments(Scope.entries, type, { it.label }) { type = it } }
            key(found?.search ?: whole ?: part) {
                when {
                    found != null -> {
                        Results(found, type, types, bottom, onRetry = { run(found.search) }) { chosen = it }
                    }

                    open != null -> {
                        Grid(bottom) {
                            wide(types)
                            tips(open.tips.orEmpty().filter(type::has)) { chosen = it }
                        }
                    }

                    part == Part.Wishlist -> {
                        Wishes(wishes.filter(type::has), types, bottom, notice) { chosen = it }
                    }

                    else -> {
                        Ideas(discover, ideas, part == Part.ForYou, type, types, scope, bottom, notice, { whole = it }) { chosen = it }
                    }
                }
            }
        }
    }
    remember(chosen, ideas, wishes, hits) { chosen?.let(discover::tip) }?.let { tip ->
        val resources = LocalResources.current
        val report = { change: suspend () -> Problem? ->
            scope.launch {
                val failed = change() ?: return@launch
                chosen = null
                snackbar.showSnackbar(resources.getString(failed.text))
            }
            Unit
        }
        ModalBottomSheet({ chosen = null }, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
            Details(tip, discover, account, report, onChoose = {
                chosen = null
                onChoose(it)
            })
        }
    }
}

@Composable
private fun Countries(
    discover: Discover,
    onChoose: (String) -> Unit,
) {
    val countries by discover.countries.collectAsState()
    val code by discover.country.collectAsState()
    val name = countries.find { it.code == code }?.name ?: return
    var choosing by remember { mutableStateOf(false) }
    val label = stringResource(R.string.country, name)
    Box {
        TextButton({ choosing = true }, Modifier.semantics { contentDescription = label }) { Text(code.uppercase()) }
        DropdownMenu(choosing, onDismissRequest = { choosing = false }) {
            countries.forEach { country ->
                DropdownMenuItem(
                    text = { Text(country.name) },
                    onClick = {
                        choosing = false
                        onChoose(country.code)
                    },
                    trailingIcon = { if (country.code == code) Icon(painterResource(R.drawable.ic_check), null) },
                )
            }
        }
    }
}

@Composable
private fun Ideas(
    discover: Discover,
    all: List<Idea>?,
    personal: Boolean,
    type: Scope,
    types: @Composable () -> Unit,
    scope: CoroutineScope,
    bottom: Dp,
    notice: (@Composable () -> Unit)?,
    onAll: (String) -> Unit,
    onChoose: (String) -> Unit,
) {
    val shown =
        all?.filter { idea ->
            idea.isPersonal == personal && !((personal || type != Scope.All) && idea.tips?.none(type::has) == true)
        }
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 16.dp, bottom = 16.dp + bottom),
        verticalArrangement = Arrangement.spacedBy(24.dp),
    ) {
        if (notice != null) item { Box(Modifier.padding(horizontal = MARGIN)) { notice() } }
        item { Box(Modifier.padding(horizontal = MARGIN)) { types() } }
        if (shown == null && notice == null) item { Loading() }
        items(shown.orEmpty(), { it.id }) { idea ->
            LaunchedEffect(idea.tips == null && idea.problem == null) { scope.launch { discover.load(idea) } }
            Shelf(idea, idea.tips?.filter(type::has), onRetry = { scope.launch { discover.load(idea) } }, { onAll(idea.id) }, onChoose)
        }
        if (shown?.isEmpty() == true) hint(R.string.no_ideas)
    }
}

private fun LazyListScope.hint(text: Int) = item { Hint(text) }

@Composable
private fun Hint(text: Int) =
    Text(
        stringResource(text),
        Modifier.fillMaxWidth().padding(24.dp, 48.dp),
        MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
    )

@Composable
private fun Shelf(
    idea: Idea,
    tips: List<Tip>?,
    onRetry: () -> Unit,
    onAll: () -> Unit,
    onChoose: (String) -> Unit,
) {
    when {
        tips == null && idea.problem != null -> {
            Column(Modifier.padding(horizontal = MARGIN), Arrangement.spacedBy(10.dp)) {
                Title(idea.title, hint = idea.reason)
                Failed(R.string.list_failed, onRetry = onRetry)
            }
        }

        tips?.isEmpty() == true -> {
            Column(Modifier.padding(horizontal = MARGIN), Arrangement.spacedBy(10.dp)) {
                Title(idea.title, hint = idea.reason)
                Muted(stringResource(R.string.no_tips))
            }
        }

        else -> {
            Strip(idea.title, if (tips == null) null else onAll, idea.reason) {
                if (tips == null) {
                    items(6) { Placeholder() }
                } else {
                    items(tips, { it.key }) { TipCell(it, Modifier.width(WIDTH), onChoose) }
                }
            }
        }
    }
}

@Composable
private fun Placeholder() {
    val color = MaterialTheme.colorScheme.surfaceContainerHighest
    Column(Modifier.width(WIDTH), Arrangement.spacedBy(8.dp)) {
        Box(Modifier.fillMaxWidth().height(WIDTH * 1.5f).background(color, RoundedCornerShape(8.dp)))
        Box(Modifier.size(WIDTH * 0.8f, 12.dp).background(color, CircleShape))
        Box(Modifier.size(WIDTH * 0.5f, 10.dp).background(color, CircleShape))
    }
}

private val WIDTH = 112.dp

@Composable
private fun Failed(
    text: Int,
    modifier: Modifier = Modifier,
    onRetry: () -> Unit,
) {
    Surface(modifier, RoundedCornerShape(12.dp), MaterialTheme.colorScheme.secondaryContainer) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(text), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            TextButton(onRetry) { Text(stringResource(R.string.try_again)) }
        }
    }
}

@Composable
private fun Grid(
    bottom: Dp,
    content: LazyGridScope.() -> Unit,
) = LazyVerticalGrid(
    COVERS,
    Modifier.fillMaxSize(),
    contentPadding = PaddingValues(16.dp, 16.dp, 16.dp, 16.dp + bottom),
    verticalArrangement = Arrangement.spacedBy(20.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
    content = content,
)

@Composable
private fun Results(
    hits: Hits,
    type: Scope,
    types: @Composable () -> Unit,
    bottom: Dp,
    onRetry: () -> Unit,
    onChoose: (String) -> Unit,
) = Grid(bottom) {
    val tips = hits.tips?.filter(type::has)
    wide(types)
    when {
        hits.problem != null -> wide { Failed(R.string.search_failed, onRetry = onRetry) }
        tips == null -> wide { Loading() }
        tips.isEmpty() -> wide { Hint(R.string.no_hits) }
        else -> tips(tips, onChoose)
    }
}

private fun LazyGridScope.tips(
    tips: List<Tip>,
    onChoose: (String) -> Unit,
) = items(tips, { it.key }) { TipCell(it, Modifier.alpha(if (it.wish == Wish.Hidden) 0.6f else 1f), onChoose) }

@Composable
private fun Wishes(
    wishes: List<Tip>,
    types: @Composable () -> Unit,
    bottom: Dp,
    notice: (@Composable () -> Unit)?,
    onChoose: (String) -> Unit,
) {
    val wanted = wishes.filter { it.wish == Wish.Wanted && it.owned == null }
    val rest = wishes.filter { it.wish == Wish.Hidden }
    Grid(bottom) {
        if (notice != null) wide { notice() }
        if (wishes.isNotEmpty()) wide(types)
        items(wanted, { it.key }) { TipCell(it, Modifier.animateItem(), onChoose) }
        if (wanted.isEmpty()) wide { Hint(R.string.no_wishes) }
        if (rest.isNotEmpty()) {
            wide { Title(stringResource(R.string.not_interested), hint = stringResource(R.string.hidden_hint)) }
            items(rest, { it.key }) { TipCell(it, Modifier.animateItem().alpha(0.7f), onChoose) }
        }
    }
}

@Composable
private fun TipCell(
    tip: Tip,
    modifier: Modifier,
    onChoose: (String) -> Unit,
) {
    Column(modifier.clickable { onChoose(tip.key) }, Arrangement.spacedBy(2.dp)) {
        Box(Modifier.padding(bottom = 4.dp)) {
            Cover(tip)
            val corner = Modifier.align(Alignment.TopEnd).padding(6.dp)
            if (tip.owned != null) {
                Mark(R.drawable.ic_check, R.string.in_library, corner)
            } else if (tip.wish == Wish.Wanted) {
                Mark(R.drawable.ic_bookmark, R.string.on_wishlist, corner)
            }
            if (tip.isFree) Badge(R.string.free, Modifier.align(Alignment.BottomEnd).padding(6.dp))
            if (tip.isAudiobook) Badge(R.string.audio, Modifier.align(Alignment.BottomStart).padding(6.dp))
        }
        Text(tip.title, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
        Text(
            tip.byline,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            overflow = TextOverflow.Ellipsis,
            maxLines = 1,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun Mark(
    icon: Int,
    label: Int,
    modifier: Modifier,
) = Box(modifier.size(24.dp).background(MaterialTheme.colorScheme.primary, CircleShape), Alignment.Center) {
    Icon(painterResource(icon), stringResource(label), Modifier.size(16.dp), MaterialTheme.colorScheme.onPrimary)
}

@Composable
private fun Badge(
    label: Int,
    modifier: Modifier,
) = Text(
    stringResource(label),
    modifier.background(MaterialTheme.colorScheme.primary, CircleShape).padding(horizontal = 8.dp, vertical = 2.dp),
    MaterialTheme.colorScheme.onPrimary,
    style = MaterialTheme.typography.labelSmall,
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Details(
    tip: Tip,
    discover: Discover,
    account: Account?,
    change: (suspend () -> Problem?) -> Unit,
    onChoose: (Long) -> Unit,
) {
    val links = LocalUriHandler.current
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val text by produceState(tip.text, tip.key) { value = discover.text(tip) }
    Column(
        Modifier.verticalScroll(rememberScrollState()).padding(24.dp, 0.dp, 24.dp, 24.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterHorizontally,
    ) {
        Cover(tip, Modifier.width(150.dp))
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(tip.title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
            Text(tip.byline, textAlign = TextAlign.Center)
            if (tip.narrators.isNotEmpty()) {
                Text(stringResource(R.string.narrated_by, tip.narrators.joinToString()), color = muted, textAlign = TextAlign.Center)
            }
            tip.place?.let { Text(it, color = muted, textAlign = TextAlign.Center) }
            Text(
                listOfNotNull(
                    tip.year,
                    stringResource(if (tip.isAudiobook) R.string.audiobook else R.string.ebook),
                    tip.rating?.let { "★ %.1f".format(it) },
                ).joinToString(" · "),
                Modifier.padding(top = 4.dp),
                muted,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        Choices(tip, discover, account, change, onChoose)
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            tip.subjects.forEach {
                Text(
                    it,
                    Modifier.background(MaterialTheme.colorScheme.secondaryContainer, CircleShape).padding(10.dp, 4.dp),
                    MaterialTheme.colorScheme.onSecondaryContainer,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (text.isNotEmpty()) SelectionContainer(Modifier.widthIn(max = 640.dp).fillMaxWidth()) { Text(text) }
        if (tip.links.isNotEmpty()) {
            Column(Modifier.widthIn(max = 640.dp).fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                Title(stringResource(R.string.find_it))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    tip.links.forEach { shop -> SuggestionChip({ runCatching { links.openUri(shop.url) } }, { Text(shop.label) }) }
                }
            }
        }
    }
}

@Composable
private fun Choices(
    tip: Tip,
    discover: Discover,
    account: Account?,
    change: (suspend () -> Problem?) -> Unit,
    onChoose: (Long) -> Unit,
) {
    var adding by remember(tip.key) { mutableStateOf(false) }
    val owned = tip.owned
    Column(Modifier.widthIn(max = 480.dp).fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        val full = Modifier.fillMaxWidth()
        if (owned != null) FilledTonalButton({ onChoose(owned) }, full) { Text(stringResource(R.string.show_in_library)) }
        if (tip.isFree && account?.isAdmin == true) {
            FilledTonalButton({
                adding = true
                change { discover.add(tip).also { adding = false } }
            }, full, enabled = !adding) { Text(stringResource(if (adding) R.string.adding else R.string.add_to_library)) }
            Text(
                stringResource(R.string.add_hint),
                Modifier.padding(bottom = 8.dp),
                MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        when {
            tip.wish == Wish.Hidden -> {
                FilledTonalButton({ change { discover.mark(tip, null) } }, full) { Text(stringResource(R.string.suggest_again)) }
            }

            owned == null -> {
                if (tip.wish == Wish.Wanted) {
                    FilledTonalButton({ change { discover.mark(tip, null) } }, full) {
                        Icon(painterResource(R.drawable.ic_bookmarked), null, Modifier.padding(end = 8.dp).size(18.dp))
                        Text(stringResource(R.string.on_wishlist))
                    }
                } else {
                    Button({ change { discover.mark(tip, Wish.Wanted) } }, full) { Text(stringResource(R.string.want_to_read)) }
                }
                TextButton({ change { discover.mark(tip, Wish.Hidden) } }) { Text(stringResource(R.string.not_interested)) }
            }
        }
    }
}
