package app.shelfmark.android

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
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
import java.io.InputStream

class OpenBook(
    val book: Book,
    val publication: Publication,
)

class Library(
    private val context: Context,
) {
    val shelf = Shelf(context.filesDir.resolve("books").path)
    private val assets = AssetRetriever(context.contentResolver, DefaultHttpClient())
    private val opener = PublicationOpener(EpubParser())

    suspend fun books(): List<Book> =
        withContext(Dispatchers.IO) {
            if (shelf.books().isEmpty()) {
                context.assets
                    .list("")
                    .orEmpty()
                    .filter { it.endsWith(".epub") }
                    .forEach { save(it, context.assets.open(it)) }
            }
            shelf.books()
        }

    suspend fun add(uri: Uri) =
        withContext(Dispatchers.IO) {
            context.contentResolver.openInputStream(uri)?.let { save(fileName(uri), it) }
        }

    suspend fun open(book: Book): OpenBook? =
        withContext(Dispatchers.IO) {
            val asset = assets.retrieve(File(book.path)).getOrElse { return@withContext null }
            val publication = opener.open(asset, allowUserInteraction = false).getOrElse { return@withContext null }
            OpenBook(book, publication)
        }

    private fun save(
        name: String,
        from: InputStream,
    ) {
        val file = File(shelf.pathFor(name))
        val part = File("$file.part")
        from.use { input -> part.outputStream().use { input.copyTo(it) } }
        part.renameTo(file)
    }

    private fun fileName(uri: Uri) =
        context.contentResolver
            .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }
            ?: "Book"
}
