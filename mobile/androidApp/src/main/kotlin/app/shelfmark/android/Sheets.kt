package app.shelfmark.android

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.ParcelFileDescriptor
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.toAndroidRectF
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.toRect
import app.shelfmark.library.Quote
import app.shelfmark.library.Snippet
import app.shelfmark.reader.Book
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Sheets
import app.shelfmark.reader.comicPages
import io.legere.pdfiumandroid.PdfiumCore
import io.legere.pdfiumandroid.api.Bookmark
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.Closeable
import java.io.File
import java.util.zip.ZipFile

private const val DOTS = 72
private const val FINE = 10_000
private const val AROUND = 60

interface Source : Closeable {
    val sheets: Sheets
    val chapters: List<Chapter>
    val isText: Boolean

    fun size(index: Int): Size

    fun draw(
        index: Int,
        bitmap: Bitmap,
        area: IntRect,
    )

    fun search(
        index: Int,
        text: Regex,
    ): List<Hit>
}

class Hit(
    val snippet: Snippet,
    val areas: List<Rect>,
)

class SheetBook(
    override val book: Book,
    override val at: Quote?,
    private val source: Source,
) : OpenBook {
    val sheets = source.sheets
    val chapters = source.chapters
    val isText = source.isText
    private val line = Dispatchers.IO.limitedParallelism(1)
    private var closed = false

    suspend fun <T : Any> ask(question: Source.() -> T): T? = withContext(line) { if (closed) null else source.question() }

    fun close() {
        CoroutineScope(line).launch {
            closed = true
            source.close()
        }
    }
}

class PdfSource(
    file: File,
) : Source {
    private val pdf = PdfiumCore().newDocument(ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY))
    override val sheets = Sheets(pdf.getPageCount())
    override val chapters = pdf.getTableOfContents().flatMap { chapters(it, 0) }
    override val isText = true

    private fun chapters(
        bookmark: Bookmark,
        level: Int,
    ): List<Chapter> {
        val index = bookmark.pageIdx.toInt()
        val chapter =
            bookmark.title?.takeIf { it.isNotBlank() && index in 0 until sheets.count }?.let {
                sheets.chapter(
                    it.trim(),
                    index,
                    level,
                )
            }
        return listOfNotNull(chapter) + bookmark.children.flatMap { chapters(it, level + 1) }
    }

    override fun size(index: Int) = pdf.getPageSize(index, DOTS).let { Size(it.width.toFloat(), it.height.toFloat()) }

    override fun draw(
        index: Int,
        bitmap: Bitmap,
        area: IntRect,
    ) {
        pdf.openPage(index)?.use { page ->
            page.renderPageBitmap(
                bitmap = bitmap,
                startX = area.left,
                startY = area.top,
                drawSizeX = area.width,
                drawSizeY = area.height,
                renderAnnot = true,
                canvasColor = Color.WHITE,
            )
        }
    }

    override fun search(
        index: Int,
        text: Regex,
    ): List<Hit> =
        pdf
            .openPage(index)
            ?.use { page ->
                page.openTextPage().use { words ->
                    val all = words.textPageGetText(0, words.textPageCountChars()).orEmpty()
                    text.findAll(all).toList().map { match ->
                        val range = intArrayOf(match.range.first, match.value.length)
                        val areas =
                            words.textPageGetRectsForRanges(range).orEmpty().map {
                                val area = page.mapRectToDevice(0, 0, FINE, FINE, 0, it.rect).apply { sort() }
                                Rect(
                                    area.left / FINE.toFloat(),
                                    area.top / FINE.toFloat(),
                                    area.right / FINE.toFloat(),
                                    area.bottom / FINE.toFloat(),
                                )
                            }
                        val before = all.substring((match.range.first - AROUND).coerceAtLeast(0), match.range.first)
                        val after = all.substring(match.range.last + 1, (match.range.last + 1 + AROUND).coerceAtMost(all.length))
                        Hit(Snippet(before, match.value, after), areas)
                    }
                }
            }.orEmpty()

    override fun close() = pdf.close()
}

class ComicSource(
    file: File,
) : Source {
    private val zip = ZipFile(file, Charsets.ISO_8859_1)
    private val pictures =
        zip
            .entries()
            .toList()
            .map { it.name }
            .comicPages()
    override val sheets = Sheets(pictures.size)
    override val chapters = emptyList<Chapter>()
    override val isText = false

    private fun read(
        index: Int,
        options: BitmapFactory.Options,
    ): Bitmap? = zip.getInputStream(zip.getEntry(pictures[index])).use { BitmapFactory.decodeStream(it, null, options) }

    override fun size(index: Int): Size {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        read(index, options)
        return Size(options.outWidth.toFloat(), options.outHeight.toFloat())
    }

    override fun draw(
        index: Int,
        bitmap: Bitmap,
        area: IntRect,
    ) {
        var sample = 1
        while (size(index).width / (sample * 2) >= area.width) sample *= 2
        val picture = read(index, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return
        Canvas(bitmap).drawBitmap(picture, null, area.toRect().toAndroidRectF(), Paint(Paint.FILTER_BITMAP_FLAG))
        picture.recycle()
    }

    override fun search(
        index: Int,
        text: Regex,
    ) = emptyList<Hit>()

    override fun close() = zip.close()
}
