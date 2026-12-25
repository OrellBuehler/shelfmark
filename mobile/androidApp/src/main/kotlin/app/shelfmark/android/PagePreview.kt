package app.shelfmark.android

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import app.shelfmark.epub.EpubReader
import app.shelfmark.epub.Locator
import app.shelfmark.epub.ReaderException
import app.shelfmark.epub.Screen
import app.shelfmark.reader.Look
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer

private const val PART = 2

@Composable
fun PagePreview(
    path: String,
    look: Look,
    progress: Double?,
    modifier: Modifier = Modifier,
) {
    val window = LocalWindowInfo.current.containerSize
    val density = LocalDensity.current.density
    val style = look.toStyle(pageEdges()).copy(scroll = false)
    val screen = Screen((window.width / PART).toUInt(), (window.height / PART).toUInt(), density / PART)
    val wanted by rememberUpdatedState(progress)
    var picture by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(path, screen, style) {
        var reader: EpubReader? = null
        try {
            snapshotFlow { wanted }.conflate().collect { at ->
                picture =
                    at?.let {
                        withContext(Dispatchers.Default) {
                            try {
                                val book = reader ?: EpubReader.open(path, screen, style).also { reader = it }
                                book.picture(at, screen.width.toInt())
                            } catch (_: ReaderException) {
                                null
                            }
                        }
                    }
            }
        } finally {
            reader?.close()
        }
    }
    picture?.let {
        val shape = RoundedCornerShape(8.dp)
        Image(
            it,
            null,
            modifier
                .width((window.width / density / 3).dp)
                .shadow(8.dp, shape)
                .border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
            contentScale = ContentScale.FillWidth,
        )
    }
}

private fun EpubReader.picture(
    progress: Double,
    width: Int,
): ImageBitmap? {
    val page = openLocator(Locator(null, totalProgress = progress)) ?: return null
    val pixels = render(page, emptyList())
    val bitmap = Bitmap.createBitmap(width, pixels.size / 4 / width, Bitmap.Config.ARGB_8888)
    bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(pixels))
    return bitmap.asImageBitmap()
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun pageEdges() = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout).asPaddingValues()
