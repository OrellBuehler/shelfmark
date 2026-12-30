package app.shelfmark.android

import android.app.SearchManager
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.MediaStore
import android.view.KeyEvent
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.Crossfade
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.core.content.IntentCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Kind
import app.shelfmark.library.Pick
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

const val SCHEME = "shelfmark"
const val READ = "read"
const val LISTEN = "listen"
const val INSIGHTS = "$SCHEME://insights"
private const val PATIENCE = 10_000L
private val VOLUME = listOf(KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_UP)

class MainActivity : ComponentActivity() {
    private val app get() = application as ShelfmarkApp
    private var passkey by mutableStateOf<String?>(null)
    private var link by mutableStateOf<Uri?>(null)
    var onVolume: ((down: Boolean) -> Unit)? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(null)
        setContent {
            val appearance by app.catalog.appearance.collectAsState()
            ShelfmarkTheme(appearance) { Screens(app.catalog, app.library) }
        }
        if (savedInstanceState == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) take(intent)
    }

    override fun onKeyDown(
        code: Int,
        event: KeyEvent,
    ): Boolean {
        val turn = onVolume?.takeIf { code in VOLUME } ?: return super.onKeyDown(code, event)
        if (event.repeatCount == 0) turn(code == KeyEvent.KEYCODE_VOLUME_DOWN)
        return true
    }

    override fun onKeyUp(
        code: Int,
        event: KeyEvent,
    ) = onVolume != null && code in VOLUME || super.onKeyUp(code, event)

    override fun onStop() {
        super.onStop()
        app.widgets.refresh()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    private fun take(intent: Intent) {
        if (intent.data?.scheme == SCHEME) {
            if (intent.data?.host == "signed-in") passkey = intent.data?.getQueryParameter("code") else link = intent.data
            return
        }
        if (intent.action == MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH) {
            lifecycleScope.launch { play(intent.getStringExtra(SearchManager.QUERY).orEmpty()) }
            return
        }
        val files =
            when (intent.action) {
                Intent.ACTION_VIEW -> listOfNotNull(intent.data)
                Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
                Intent.ACTION_SEND_MULTIPLE ->
                    IntentCompat
                        .getParcelableArrayListExtra(
                            intent,
                            Intent.EXTRA_STREAM,
                            Uri::class.java,
                        ).orEmpty()
                else -> emptyList()
            }
        if (files.isEmpty()) return
        if (app.catalog.account.value
                ?.isAdmin == true
        ) {
            app.library.add(files)
        } else {
            Toast.makeText(this, R.string.only_admins, Toast.LENGTH_LONG).show()
        }
    }

    private suspend fun play(spoken: String) {
        val library = app.catalog.car.load() ?: return
        val found = library.find(spoken).firstOrNull()
        if (found == null) {
            Toast.makeText(this, R.string.no_audiobook_found, Toast.LENGTH_LONG).show()
        } else {
            app.library.listen(found.entry)
        }
    }

    @Composable
    private fun Screens(
        catalog: Catalog,
        library: Library,
    ) {
        val account by catalog.account.collectAsState()
        val scope = rememberCoroutineScope()
        val pages = rememberSaveableStateHolder()
        val steps = remember { mutableStateListOf<Route>() }
        var page by remember { mutableStateOf(Page.Home) }
        var open by remember { mutableStateOf<OpenBook?>(null) }
        var signsIn by remember { mutableStateOf(false) }
        var listens by remember { mutableStateOf(false) }
        var adds by remember { mutableStateOf(false) }
        val imports by catalog.imports.all.collectAsState()
        val playing by catalog.player.playing.collectAsState()
        val book = open

        LaunchedEffect(catalog) {
            repeatOnLifecycle(Lifecycle.State.STARTED) { if (catalog.account.value?.signedIn == true) catalog.refresh() }
        }
        LaunchedEffect(link) {
            val link = link ?: return@LaunchedEffect
            val id = link.lastPathSegment?.toLongOrNull()
            if (id == null) {
                open = null
                listens = false
                steps.clear()
                page = Page.Stats
            } else if (open?.book?.id != id) {
                val entry = withTimeoutOrNull(PATIENCE) { catalog.entry(id).filterNotNull().first() }
                if (entry != null && link.host == LISTEN) library.listen(entry)
                if (entry != null && link.host == READ) library.open(entry)?.let { open = it }
            }
            this@MainActivity.link = null
        }
        LaunchedEffect(imports.size) { adds = imports.isNotEmpty() }
        when {
            book != null -> {
                key(book) {
                    ReaderScreen(
                        activity = this,
                        catalog = catalog,
                        library = library,
                        open = book,
                        onClose = { open = null },
                    )
                }
            }

            account == null || signsIn -> {
                BackHandler(signsIn) { signsIn = false }
                SignInScreen(catalog, account, passkey, onPasskeyUsed = { passkey = null }, onDone = { signsIn = false })
            }

            else -> {
                val go = { step: Route -> if (steps.lastOrNull() != step) steps += step }
                val choose = { id: Long -> go(Route.Book(id)) }
                val pick = { pick: Pick -> go(Route.Shelf(pick)) }
                val signIn = { signsIn = true }
                val back: () -> Unit = {
                    val left = steps.removeLastOrNull()
                    if (left == null) {
                        page = Page.Home
                    } else if (left !in steps) {
                        pages.removeState(left.key)
                    }
                }
                BackHandler(steps.lastOrNull() !is Route.Edit && (steps.isNotEmpty() || page != Page.Home), back)
                val mini = @Composable { MiniPlayer(catalog.player, onOpen = { listens = true }) }
                val bar =
                    @Composable {
                        Column {
                            mini()
                            Bar(page) { page = it }
                        }
                    }
                if (adds) {
                    ImportSheet(
                        imports,
                        onChoose = {
                            adds = false
                            choose(it)
                            catalog.imports.clear()
                        },
                        onDismiss = {
                            adds = false
                            catalog.imports.clear()
                        },
                    )
                }
                BackHandler(listens && playing != null) { listens = false }
                LaunchedEffect(playing == null) { if (playing == null) listens = false }
                AnimatedContent(
                    listens && playing != null,
                    transitionSpec = {
                        if (targetState) {
                            ContentTransform(slideInVertically { it }, ExitTransition.KeepUntilTransitionsFinished, 1f)
                        } else {
                            ContentTransform(EnterTransition.None, slideOutVertically { it }, -1f)
                        }
                    },
                ) { listening ->
                    if (listening) {
                        val now = remember { mutableStateOf(playing) }
                        playing?.let { now.value = it }
                        now.value?.let { PlayerScreen(catalog, it, onClose = { listens = false }) }
                    } else {
                        Crossfade(steps.lastOrNull() ?: page) { shown ->
                            pages.SaveableStateProvider(shown.key) {
                                when (shown) {
                                    is Route.Book -> {
                                        val edit = { catalog.find(shown.id)?.let { go(Route.Edit(it)) } }
                                        BookScreen(catalog, library, shown.id, { open = it }, choose, pick, { edit() }, back, mini)
                                    }

                                    is Route.Edit -> {
                                        EditScreen(catalog, shown.entry, onBack = back, onDeleted = {
                                            steps.removeAll { it == shown || it == Route.Book(shown.entry.id) }
                                        })
                                    }

                                    is Route.Shelf -> ShelfScreen(catalog, shown.pick, choose, signIn, back, mini)
                                    is Route.Browse -> BrowseScreen(catalog, shown.kind, pick, back, mini)
                                    is Route.Inside -> {
                                        InsideScreen(catalog, library, shown.search, { open = it }, choose, signIn, back, mini)
                                    }

                                    is Route.Files -> FilesScreen(catalog, shown.target, back)
                                    is Route.Sent -> SentScreen(catalog, shown.target, back)
                                    Route.Words -> WordsScreen(catalog, choose, back)
                                    Route.Highlights -> HighlightsScreen(catalog, library, choose, { open = it }, back, mini)
                                    Route.Settings -> SettingsScreen(catalog, signIn, back)
                                    Page.Home -> {
                                        HomeScreen(
                                            catalog,
                                            library,
                                            choose,
                                            { open = it },
                                            onLane = {
                                                catalog.show(it)
                                                page = Page.Library
                                            },
                                            { page = Page.Stats },
                                            { go(Route.Highlights) },
                                            { go(Route.Settings) },
                                            signIn,
                                            { adds = true },
                                            bar,
                                        )
                                    }

                                    Page.Library -> {
                                        val discover = { search: String ->
                                            scope.launch { catalog.discover.search(search) }
                                            page = Page.Discover
                                        }
                                        val inside = { search: String -> go(Route.Inside(search)) }
                                        LibraryScreen(catalog, choose, pick, { go(Route.Browse(it)) }, inside, discover, signIn, bar)
                                    }

                                    Page.Discover -> DiscoverScreen(catalog, choose, signIn, bar)
                                    Page.Stats -> StatsScreen(catalog, choose, { go(Route.Words) }, { go(Route.Highlights) }, signIn, bar)
                                    Page.Devices -> DevicesScreen(catalog, { go(Route.Files(it)) }, { go(Route.Sent(it)) }, signIn, bar)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private sealed interface Route {
    val key: String

    data class Book(
        val id: Long,
    ) : Route {
        override val key get() = "book $id"
    }

    data class Edit(
        val entry: Entry,
    ) : Route {
        override val key get() = "edit ${entry.id}"
    }

    data class Shelf(
        val pick: Pick,
    ) : Route {
        override val key get() = "shelf ${pick.kind} ${pick.name}"
    }

    data class Browse(
        val kind: Kind,
    ) : Route {
        override val key get() = "browse"
    }

    data class Inside(
        val search: String,
    ) : Route {
        override val key get() = "inside"
    }

    data class Files(
        val target: String,
    ) : Route {
        override val key get() = "files $target"
    }

    data class Sent(
        val target: String,
    ) : Route {
        override val key get() = "sent $target"
    }

    data object Words : Route {
        override val key get() = "words"
    }

    data object Highlights : Route {
        override val key get() = "highlights"
    }

    data object Settings : Route {
        override val key get() = "settings"
    }
}

private enum class Page(
    val icon: Int,
    val label: Int,
) : Route {
    Home(R.drawable.ic_home, R.string.home),
    Library(R.drawable.ic_library, R.string.library),
    Discover(R.drawable.ic_discover, R.string.discover),
    Stats(R.drawable.ic_stats, R.string.stats),
    Devices(R.drawable.ic_devices, R.string.devices),
    ;

    override val key get() = name
}

@Composable
private fun Bar(
    page: Page,
    onPage: (Page) -> Unit,
) {
    NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
        Page.entries.forEach {
            NavigationBarItem(
                it == page,
                { onPage(it) },
                { Icon(painterResource(it.icon), null) },
                label = { Short(stringResource(it.label)) },
            )
        }
    }
}
