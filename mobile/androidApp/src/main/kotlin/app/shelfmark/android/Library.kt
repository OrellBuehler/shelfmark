package app.shelfmark.android

import android.content.Context
import android.net.Uri
import android.widget.Toast
import app.shelfmark.epub.EpubReader
import app.shelfmark.epub.ReaderException
import app.shelfmark.epub.Screen
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.reader.Book
import app.shelfmark.reader.Shelf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

sealed interface OpenBook {
    val book: Book
}

class TextBook(
    override val book: Book,
    val reader: EpubReader,
) : OpenBook

class Library(
    private val context: Context,
    private val catalog: Catalog,
) {
    val speaker by lazy { PhoneSpeaker(context, catalog.player).also { catalog.player.speaker = it } }
    val voice by lazy { VoiceControls(context, catalog) }
    val shelf = Shelf(context.filesDir.resolve("books").path)
    private val scope = MainScope()

    fun add(files: List<Uri>) {
        scope.launch { catalog.imports.add(files.map { context.upload(it) }) }
    }

    fun listen(entry: Entry) {
        speaker
        catalog.player.open(entry)
    }

    suspend fun open(entry: Entry): OpenBook? {
        val file = entry.file ?: catalog.download(entry) ?: return null
        val book = open(Book(entry.id, entry.title, file))
        if (book == null) Toast.makeText(context, R.string.cannot_open, Toast.LENGTH_LONG).show()
        return book
    }

    suspend fun open(book: Book): OpenBook? =
        withContext(Dispatchers.IO) {
            when (File(book.path).extension) {
                "pdf" -> openSheets(book) { PdfSource(it) }
                "cbz" -> openSheets(book) { ComicSource(it) }
                else -> openText(book)
            }
        }

    private fun openSheets(
        book: Book,
        read: (File) -> Source,
    ): OpenBook? =
        try {
            SheetBook(book, read(File(book.path))).takeIf { it.sheets.count > 0 }
        } catch (_: IOException) {
            null
        }

    private fun openText(book: Book): OpenBook? {
        val display = context.resources.displayMetrics
        val screen = Screen(display.widthPixels.toUInt(), display.heightPixels.toUInt(), display.density)
        return try {
            val style =
                catalog.reader.value.look
                    .toStyle()
            TextBook(book, EpubReader.open(book.path, screen, style))
        } catch (_: ReaderException) {
            null
        }
    }
}
