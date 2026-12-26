package app.shelfmark.android

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.shelfmark.reader.Look
import app.shelfmark.reader.Place
import java.io.Closeable
import kotlin.math.abs

private const val AHEAD = 4
private const val WIDEST = 0.68f

interface Leaf {
    val key: String
    val place: Place

    suspend fun beside(forward: Boolean): Leaf?

    suspend fun picture(size: IntSize): ImageBitmap?
}

interface Leaves : Closeable {
    val isRightToLeft: Boolean get() = false
    val filter: ColorFilter? get() = null

    suspend fun at(progress: Double?): Leaf?

    override fun close() {}
}

private class Wish(
    val progress: Double?,
)

private data class Step(
    val wish: Wish,
    val row: List<Leaf>,
    val forward: Boolean?,
)

class Flip(
    private val leaves: Leaves,
) : Closeable by leaves {
    val list = LazyListState()
    val isRightToLeft = leaves.isRightToLeft
    val filter = leaves.filter
    var row by mutableStateOf(emptyList<Leaf>())
        private set
    var home by mutableStateOf<Leaf?>(null)
        private set
    private var wish by mutableStateOf(Wish(null))
    private var shown: Wish? = null
    private var starts by mutableStateOf(false)
    private var ends by mutableStateOf(false)
    private var slides by mutableStateOf(false)
    private var rested: Leaf? = null
    val current by derivedStateOf { if (slides) rested else centered() }

    private fun centered(): Leaf? {
        val info = list.layoutInfo
        val middle = (info.viewportStartOffset + info.viewportEndOffset) / 2
        val item = info.visibleItemsInfo.minByOrNull { abs(it.offset + it.size / 2 - middle) }
        return row.find { it.key == item?.key }
    }

    private fun missing(): Boolean? {
        val info = list.layoutInfo
        val seen = info.visibleItemsInfo
        return when {
            seen.isEmpty() || info.totalItemsCount != row.size -> null
            !ends && seen.last().index > row.lastIndex - AHEAD -> true
            !starts && seen.first().index < AHEAD -> false
            else -> null
        }
    }

    fun look(
        progress: Double?,
        rests: Boolean = true,
    ) {
        if (!slides) rested = current
        slides = !rests
        wish = Wish(progress)
    }

    suspend fun follow() =
        snapshotFlow { Step(wish, row, missing()) }.collect { (wish, row, forward) ->
            if (wish !== shown) {
                val leaf = leaves.at(wish.progress) ?: return@collect
                if (wish.progress == null) home = leaf
                shown = wish
                starts = false
                ends = false
                list.requestScrollToItem(0)
                this.row = listOf(leaf)
            } else if (forward != null) {
                val next = (if (forward) row.last() else row.first()).beside(forward)
                when {
                    next == null -> if (forward) ends = true else starts = true
                    forward -> this.row = row + next
                    else -> this.row = listOf(next) + row
                }
            }
        }
}

@Composable
fun FlipPreview(
    flip: Flip,
    look: Look,
    label: @Composable (Place) -> String,
    back: @Composable (Place) -> String,
    onOpen: (Leaf) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    LaunchedEffect(flip) { flip.follow() }
    val window = LocalWindowInfo.current.containerSize
    val direction = if (flip.isRightToLeft) LayoutDirection.Rtl else LayoutDirection.Ltr
    BoxWithConstraints(modifier, Alignment.Center) {
        val ratio = window.width.toFloat() / window.height
        val height = minOf(maxHeight - 96.dp, maxWidth * WIDEST / ratio).coerceAtLeast(48.dp)
        val width = height * ratio
        val size = with(LocalDensity.current) { IntSize(width.roundToPx(), height.roundToPx()) }
        CompositionLocalProvider(LocalLayoutDirection provides direction) {
            LazyRow(
                Modifier.fillMaxSize(),
                flip.list,
                PaddingValues(horizontal = (maxWidth - width) / 2),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
                flingBehavior = rememberSnapFlingBehavior(flip.list, SnapPosition.Center),
            ) {
                items(flip.row, { it.key }) { leaf ->
                    Box(Modifier.size(width, height), Alignment.Center) {
                        LeafPicture(leaf, size, look, flip.filter, label(leaf.place), leaf.key == flip.home?.key) { onOpen(leaf) }
                    }
                }
            }
        }
        val home = flip.home
        if (home != null && flip.current.let { it != null && it.key != home.key }) {
            FilledTonalButton(onBack, Modifier.align(Alignment.BottomCenter).padding(bottom = 4.dp)) {
                Text(back(home.place))
            }
        }
    }
}

@Composable
private fun LeafPicture(
    leaf: Leaf,
    size: IntSize,
    look: Look,
    filter: ColorFilter?,
    label: String,
    isHome: Boolean,
    onOpen: () -> Unit,
) {
    val picture by produceState<ImageBitmap?>(null, leaf, size) { value = leaf.picture(size) }
    val shape = RoundedCornerShape(8.dp)
    val shown = picture
    val edge = if (isHome) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
    Box(
        (if (shown == null) Modifier.fillMaxSize() else Modifier.aspectRatio(shown.width.toFloat() / shown.height))
            .shadow(4.dp, shape)
            .background(Color(look.paper.background))
            .border(if (isHome) 2.dp else 1.dp, edge, shape)
            .clip(shape)
            .clickable(onClick = onOpen)
            .semantics { contentDescription = label },
    ) {
        if (shown != null) Image(shown, null, Modifier.fillMaxSize(), colorFilter = filter)
    }
}
