package app.shelfmark.android

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import app.shelfmark.library.Upload
import coil3.imageLoader
import coil3.request.ImageRequest
import coil3.request.allowHardware
import coil3.toBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.util.UUID

private const val LARGEST = 1600

suspend fun Context.upload(uri: Uri): Upload =
    withContext(Dispatchers.IO) {
        val copy = newUpload()
        var name = uri.lastPathSegment.orEmpty().substringAfterLast('/')
        try {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { row ->
                if (row.moveToFirst()) name = row.getString(0) ?: name
            }
            contentResolver.openInputStream(uri)?.use { from -> copy.outputStream().use { from.copyTo(it) } }
        } catch (_: IOException) {
            copy.delete()
        } catch (_: SecurityException) {
            copy.delete()
        }
        Upload(name, copy.path)
    }

suspend fun Context.picture(uri: Uri): File? {
    val request =
        ImageRequest
            .Builder(this)
            .data(uri)
            .size(LARGEST)
            .allowHardware(false)
            .build()
    val picture = imageLoader.execute(request).image?.toBitmap() ?: return null
    return withContext(Dispatchers.IO) {
        newUpload().also { file -> file.outputStream().use { picture.compress(Bitmap.CompressFormat.JPEG, 90, it) } }
    }
}

private fun Context.newUpload() = File(File(cacheDir, "uploads").apply { mkdirs() }, UUID.randomUUID().toString())
