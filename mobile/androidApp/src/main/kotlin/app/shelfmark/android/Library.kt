package app.shelfmark.android

import android.content.Context
import app.shelfmark.epub.EpubReader
import app.shelfmark.epub.ReaderException
import app.shelfmark.epub.Screen
import app.shelfmark.reader.Book
import app.shelfmark.reader.Engine
import app.shelfmark.reader.Shelf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.readium.r2.shared.publication.Publication
import org.readium.r2.shared.util.asset.AssetRetriever
import org.readium.r2.shared.util.getOrElse
import org.readium.r2.shared.util.http.DefaultHttpClient
import org.readium.r2.streamer.PublicationOpener
import org.readium.r2.streamer.parser.epub.EpubParser
import java.io.File

sealed interface OpenBook {
    val book: Book
}

class ReadiumBook(
    override val book: Book,
    val publication: Publication,
) : OpenBook

class RustBook(
    override val book: Book,
    val reader: EpubReader,
) : OpenBook

class Library(
    private val context: Context,
) {
    val shelf = Shelf(context.filesDir.resolve("books").path)
    private val assets = AssetRetriever(context.contentResolver, DefaultHttpClient())
    private val opener = PublicationOpener(EpubParser())

    suspend fun open(book: Book): OpenBook? =
        withContext(Dispatchers.IO) {
            when (shelf.look().engine) {
                Engine.Readium -> openWithReadium(book)
                Engine.Rust -> openWithRust(book)
            }
        }

    private suspend fun openWithReadium(book: Book): OpenBook? {
        val asset = assets.retrieve(File(book.path)).getOrElse { return null }
        val publication = opener.open(asset, allowUserInteraction = false).getOrElse { return null }
        return ReadiumBook(book, publication)
    }

    private fun openWithRust(book: Book): OpenBook? {
        val display = context.resources.displayMetrics
        val screen = Screen(display.widthPixels.toUInt(), display.heightPixels.toUInt(), display.density)
        return try {
            RustBook(book, EpubReader.open(book.path, screen, shelf.look().toStyle()))
        } catch (_: ReaderException) {
            null
        }
    }
}
