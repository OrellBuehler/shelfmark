package app.shelfmark.android

import android.os.Bundle
import android.view.ActionMode
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.shelfmark.library.Catalog
import app.shelfmark.library.Pick
import kotlinx.coroutines.launch

class MainActivity : FragmentActivity() {
    var onSelecting: ((ActionMode.Callback) -> ActionMode)? = null

    override fun onWindowStartingActionMode(
        callback: ActionMode.Callback,
        type: Int,
    ): ActionMode? =
        onSelecting?.takeIf { type == ActionMode.TYPE_FLOATING }?.invoke(callback) ?: super.onWindowStartingActionMode(callback, type)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(null)
        val app = application as ShelfmarkApp
        setContent { ShelfmarkTheme { Screens(app.catalog, app.library) } }
    }

    @Composable
    private fun Screens(
        catalog: Catalog,
        library: Library,
    ) {
        val account by catalog.account.collectAsState()
        val scope = rememberCoroutineScope()
        val grid = rememberLazyGridState()
        val stats = rememberLazyGridState()
        var chosen by remember { mutableStateOf<Long?>(null) }
        var page by remember { mutableStateOf(Page.Library) }
        var open by remember { mutableStateOf<OpenBook?>(null) }
        var signsIn by remember { mutableStateOf(false) }
        val book = open

        LaunchedEffect(catalog) {
            repeatOnLifecycle(Lifecycle.State.STARTED) { if (catalog.account.value?.signedIn == true) catalog.refresh() }
        }
        when {
            book != null -> {
                key(book) {
                    ReaderScreen(
                        activity = this,
                        catalog = catalog,
                        shelf = library.shelf,
                        open = book,
                        onReopen = { scope.launch { open = library.open(book.book) } },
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
                    chosen = null
                }
                Crossfade(page to chosen) { (shown, id) ->
                    when {
                        id != null -> BookScreen(catalog, library, id, onOpen = { open = it }, pick, onBack = { chosen = null })
                        shown == Page.Browse -> BrowseScreen(catalog, pick, onBack = { page = Page.Library })
                        shown == Page.Stats ->
                            StatsScreen(catalog, stats, { chosen = it }, onSignIn = { signsIn = true }, onBack = {
                                page =
                                    Page.Library
                            })
                        else -> LibraryScreen(catalog, grid, { chosen = it }, { page = it }, onSignIn = { signsIn = true })
                    }
                }
                BackHandler(chosen != null || page != Page.Library) {
                    if (chosen == null) page = Page.Library
                    chosen = null
                }
            }
        }
    }
}

enum class Page { Library, Browse, Stats }
