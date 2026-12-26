package app.shelfmark.android

import android.content.Intent
import android.net.Uri
import android.os.Bundle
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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.core.content.IntentCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Pick

private val VOLUME = listOf(KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_UP)

class MainActivity : ComponentActivity() {
    private val app get() = application as ShelfmarkApp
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

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    private fun take(intent: Intent) {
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

    @Composable
    private fun Screens(
        catalog: Catalog,
        library: Library,
    ) {
        val account by catalog.account.collectAsState()
        val pages = rememberSaveableStateHolder()
        var chosen by remember { mutableStateOf<Long?>(null) }
        var edits by remember { mutableStateOf<Entry?>(null) }
        var browses by remember { mutableStateOf(false) }
        var learns by remember { mutableStateOf(false) }
        var settles by remember { mutableStateOf(false) }
        var files by remember { mutableStateOf<String?>(null) }
        var page by remember { mutableStateOf(Page.Library) }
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
                SignInScreen(catalog, account, onDone = { signsIn = false })
            }

            else -> {
                val pick = { pick: Pick ->
                    catalog.browse(pick)
                    page = Page.Library
                    browses = false
                    files = null
                    learns = false
                    settles = false
                    chosen = null
                }
                val choose = { id: Long -> chosen = id }
                val signIn = { signsIn = true }
                val back = {
                    when {
                        chosen != null -> chosen = null
                        browses -> browses = false
                        files != null -> files = null
                        learns -> learns = false
                        settles -> settles = false
                        else -> page = Page.Library
                    }
                }
                BackHandler(
                    edits == null && (chosen != null || browses || files != null || learns || settles || page != Page.Library),
                    back,
                )
                val top =
                    when {
                        browses -> BROWSE
                        learns -> WORDS
                        settles -> SETTINGS
                        else -> page
                    }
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
                        Crossfade(edits ?: chosen ?: files ?: top) { shown ->
                            pages.SaveableStateProvider(if (shown is Entry) EDIT else shown) {
                                when (shown) {
                                    is Entry -> {
                                        EditScreen(catalog, shown, onBack = { edits = null }, onDeleted = {
                                            edits = null
                                            chosen = null
                                        })
                                    }

                                    is Long -> {
                                        val edit = { edits = catalog.find(shown) }
                                        BookScreen(catalog, library, shown, onOpen = { open = it }, pick, edit, back, mini)
                                    }

                                    BROWSE -> BrowseScreen(catalog, pick, back)
                                    WORDS -> WordsScreen(catalog, choose, back)
                                    SETTINGS -> SettingsScreen(catalog, signIn, back)
                                    is String -> FilesScreen(catalog, shown, back)
                                    Page.Discover -> DiscoverScreen(catalog, choose, signIn, bar)
                                    Page.Stats -> StatsScreen(catalog, choose, { learns = true }, signIn, bar)
                                    Page.Devices -> DevicesScreen(catalog, { files = it }, signIn, bar)
                                    else -> {
                                        val browse = { browses = true }
                                        LibraryScreen(
                                            catalog,
                                            library,
                                            choose,
                                            { open = it },
                                            browse,
                                            { settles = true },
                                            signIn,
                                            { adds = true },
                                            bar,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private const val BROWSE = "browse"
private const val WORDS = "words"
private const val SETTINGS = "settings"
private const val EDIT = "edit"

private enum class Page(
    val icon: Int,
    val label: Int,
) {
    Library(R.drawable.ic_library, R.string.library),
    Discover(R.drawable.ic_discover, R.string.discover),
    Stats(R.drawable.ic_stats, R.string.stats),
    Devices(R.drawable.ic_devices, R.string.devices),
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
                label = { Text(stringResource(it.label)) },
            )
        }
    }
}
