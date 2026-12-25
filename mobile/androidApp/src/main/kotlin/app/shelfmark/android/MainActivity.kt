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
        var chosen by remember { mutableStateOf<Long?>(null) }
        var browses by remember { mutableStateOf(false) }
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
                Crossfade(browses to chosen) { (browsing, id) ->
                    if (browsing) {
                        val pick = { pick: Pick ->
                            catalog.browse(pick)
                            browses = false
                        }
                        BrowseScreen(catalog, pick, onBack = { browses = false })
                    } else if (id == null) {
                        LibraryScreen(catalog, grid, { chosen = it }, onBrowse = { browses = true }, onSignIn = { signsIn = true })
                    } else {
                        BookScreen(catalog, library, id, onOpen = { open = it }, onBack = { chosen = null })
                    }
                }
                BackHandler(chosen != null || browses) {
                    chosen = null
                    browses = false
                }
            }
        }
    }
}
