package app.shelfmark.android

import android.content.Context
import app.shelfmark.reader.Book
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

class OpenBook(
    val book: Book,
    val publication: Publication,
)

class Library(
    context: Context,
) {
    val shelf = Shelf(context.filesDir.resolve("books").path)
    private val assets = AssetRetriever(context.contentResolver, DefaultHttpClient())
    private val opener = PublicationOpener(EpubParser())

    suspend fun open(book: Book): OpenBook? =
        withContext(Dispatchers.IO) {
            val asset = assets.retrieve(File(book.path)).getOrElse { return@withContext null }
            val publication = opener.open(asset, allowUserInteraction = false).getOrElse { return@withContext null }
            OpenBook(book, publication)
        }
}
