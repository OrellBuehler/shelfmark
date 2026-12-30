package app.shelfmark.android

import android.content.ContentProvider
import android.content.ContentValues
import android.net.Uri
import android.os.ParcelFileDescriptor
import app.shelfmark.library.Entry
import kotlinx.coroutines.runBlocking
import java.io.File
import java.io.FileNotFoundException
import java.util.UUID

class CoverProvider : ContentProvider() {
    override fun onCreate() = true

    override fun openFile(
        uri: Uri,
        mode: String,
    ): ParcelFileDescriptor {
        val id = uri.lastPathSegment?.toLongOrNull()?.takeIf { uri.pathSegments.first() == KEY }
        val catalog = (context?.applicationContext as ShelfmarkApp).catalog
        val file =
            runBlocking {
                catalog.car.load()
                id?.let(catalog::find)?.let { catalog.cover(it, WIDTH) }
            } ?: throw FileNotFoundException("$uri")
        return ParcelFileDescriptor.open(File(file), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri) = "image/*"

    override fun query(
        uri: Uri,
        projection: Array<String>?,
        selection: String?,
        selectionArgs: Array<String>?,
        sortOrder: String?,
    ) = null

    override fun insert(
        uri: Uri,
        values: ContentValues?,
    ) = null

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<String>?,
    ) = 0

    override fun delete(
        uri: Uri,
        selection: String?,
        selectionArgs: Array<String>?,
    ) = 0

    companion object {
        private const val WIDTH = 400
        private val KEY = UUID.randomUUID().toString()

        fun address(entry: Entry): Uri? {
            if (!entry.pictured) return null
            return Uri
                .Builder()
                .scheme("content")
                .authority("app.shelfmark.android.covers")
                .appendPath(KEY)
                .appendPath("${entry.id}")
                .appendQueryParameter("at", entry.lastModified)
                .build()
        }
    }
}
