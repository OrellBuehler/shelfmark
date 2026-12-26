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
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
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
    picture?.let { Preview(it, (window.width / density / 3).dp, modifier) }
}

@Composable
fun SheetPreview(
    open: SheetBook,
    look: Look,
    progress: Double?,
    modifier: Modifier = Modifier,
) {
    val window = LocalWindowInfo.current.containerSize
    val wanted by rememberUpdatedState(progress)
    var picture by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(open, window) {
        snapshotFlow { wanted?.let { open.sheets.index(it) } }.conflate().collect { index ->
            picture = index?.let { open.picture(it, IntSize(window.width / 3, window.height / 3)) }
        }
    }
    val filter = remember(look.paper) { look.paper.filter().takeIf { open.isText } }
    picture?.let { Preview(it, with(LocalDensity.current) { it.width.toDp() }, modifier, filter) }
}

@Composable
private fun Preview(
    picture: ImageBitmap,
    width: Dp,
    modifier: Modifier,
    filter: ColorFilter? = null,
) {
    val shape = RoundedCornerShape(8.dp)
    Image(
        picture,
        null,
        modifier.width(width).shadow(8.dp, shape).border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
        contentScale = ContentScale.FillWidth,
        colorFilter = filter,
    )
}

fun EpubReader.picture(
    progress: Double,
    width: Int,
): ImageBitmap? {
    val page = openLocator(Locator(null, totalProgress = progress)) ?: return null
    return render(page, emptyList()).toPicture(width)
}

fun ByteArray.toPicture(width: Int): ImageBitmap {
    val bitmap = Bitmap.createBitmap(width, size / 4 / width, Bitmap.Config.ARGB_8888)
    bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(this))
    return bitmap.asImageBitmap()
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun pageEdges() = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout).asPaddingValues()
