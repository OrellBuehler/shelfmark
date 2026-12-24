package app.shelfmark.android

import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.fragment.app.FragmentActivity

class MainActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(null)
        val library = Library(this)
        setContent {
            ShelfmarkTheme {
                var open by remember { mutableStateOf<OpenBook?>(null) }
                when (val book = open) {
                    null -> ShelfScreen(library, onOpen = { open = it })
                    else -> ReaderScreen(this, library.shelf, book, onClose = { open = null })
                }
            }
        }
    }
}
