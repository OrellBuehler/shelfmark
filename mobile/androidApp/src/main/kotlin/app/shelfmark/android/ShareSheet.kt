package app.shelfmark.android

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import app.shelfmark.library.Entry
import app.shelfmark.library.signed
import app.shelfmark.reader.Paper
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val LONG = 280

fun Context.share(text: String) = share(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text))

private fun Context.share(send: Intent) = startActivity(Intent.createChooser(send, null))

private suspend fun Context.share(picture: Bitmap) {
    val address =
        withContext(Dispatchers.IO) {
            val file = cacheDir.resolve("shared/quote.png")
            file.parentFile?.mkdirs()
            file.outputStream().use { picture.copy(Bitmap.Config.ARGB_8888, false).compress(Bitmap.CompressFormat.PNG, 100, it) }
            FileProvider.getUriForFile(this@share, "$packageName.files", file)
        }
    val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, address)
    send.clipData = ClipData.newRawUri(null, address)
    share(send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShareSheet(
    text: String,
    entry: Entry,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val layer = rememberGraphicsLayer()
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 24.dp),
            Arrangement.spacedBy(16.dp),
        ) {
            QuoteCard(
                text,
                entry,
                Modifier.drawWithContent {
                    layer.record { this@drawWithContent.drawContent() }
                    drawLayer(layer)
                },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedButton({ context.share(signed(text, entry.title, entry.authors)) }, Modifier.weight(1f)) {
                    Text(stringResource(R.string.share_text))
                }
                Button({ scope.launch { context.share(layer.toImageBitmap().asAndroidBitmap()) } }, Modifier.weight(1f)) {
                    Text(stringResource(R.string.share_picture))
                }
            }
        }
    }
}

@Composable
fun QuoteCard(
    text: String,
    entry: Entry,
    modifier: Modifier = Modifier,
) {
    val ink = Color(Paper.Light.ink)
    val quote = MaterialTheme.typography.titleLarge
    Column(modifier.fillMaxWidth().background(Color(Paper.Light.background)).padding(24.dp), Arrangement.spacedBy(24.dp)) {
        Text(
            "“${text.trim()}”",
            color = ink,
            fontFamily = FontFamily.Serif,
            style = if (text.length > LONG) quote.copy(fontSize = 17.sp, lineHeight = 25.sp) else quote.copy(lineHeight = 32.sp),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(entry, Modifier.width(48.dp), titled = false)
            Column {
                Text(entry.title, color = ink, fontWeight = FontWeight.SemiBold)
                Text(entry.byline, color = ink.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}
