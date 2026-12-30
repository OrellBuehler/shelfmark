package app.shelfmark.android

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RectF
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.graphics.createBitmap
import androidx.core.net.toUri
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.LocalSize
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.LinearProgressIndicator
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.updateAll
import androidx.glance.background
import androidx.glance.color.ColorProvider
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ContentScale
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxHeight
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextAlign
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import app.shelfmark.library.Appearance
import app.shelfmark.library.Brightness
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Glimpse
import app.shelfmark.library.Started
import app.shelfmark.library.Tally
import app.shelfmark.reader.Palette
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

private val SMALL = DpSize(110.dp, 110.dp)
private val SQUARE = DpSize(110.dp, 145.dp)
private val WIDE = DpSize(250.dp, 110.dp)
private val TALL = DpSize(250.dp, 150.dp)
private const val COVER = 240f
private const val RING = 120f

class Seen(
    val glimpse: Glimpse,
    val cover: Bitmap?,
)

class Widgets(
    private val context: Context,
    private val catalog: Catalog,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val latest = MutableStateFlow<Seen?>(null)
    val seen: StateFlow<Seen?> = latest.asStateFlow()
    private val all = listOf(BookWidget(), TodayWidget())

    fun follow() {
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_APP_WIDGETS)) return
        scope.launch { catalog.glimpses.collect { show(it) } }
    }

    fun refresh() {
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_APP_WIDGETS)) return
        scope.launch { show(catalog.glimpse()) }
    }

    suspend fun load() {
        latest.value = read(catalog.glimpse())
    }

    suspend fun freshen() {
        catalog.freshen()
        load()
    }

    private suspend fun show(glimpse: Glimpse) {
        latest.value = read(glimpse)
        all.forEach { it.updateAll(context) }
    }

    private suspend fun read(glimpse: Glimpse) = Seen(glimpse, glimpse.book?.entry?.let { draw(it, catalog.cover(it, 400)) })
}

class BookWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget = BookWidget()
}

class TodayWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget = TodayWidget()
}

class BookWidget : Widget(setOf(SMALL, WIDE, TALL)) {
    @Composable
    override fun Content(seen: Seen) {
        val book = seen.glimpse.book
        when {
            !seen.glimpse.hasAccount -> Hint(R.string.widget_sign_in, seen)
            book == null -> Hint(R.string.widget_no_book, seen)
            LocalSize.current.width < WIDE.width -> SmallBook(book, seen)
            else -> WideBook(book, seen)
        }
    }
}

class TodayWidget : Widget(setOf(SMALL, SQUARE)) {
    @Composable
    override fun Content(seen: Seen) {
        if (seen.glimpse.hasAccount) Today(seen.glimpse) else Hint(R.string.widget_sign_in, seen)
    }
}

abstract class Widget(
    sizes: Set<DpSize>,
) : GlanceAppWidget() {
    override val sizeMode = SizeMode.Responsive(sizes)

    override suspend fun provideGlance(
        context: Context,
        id: GlanceId,
    ) {
        val widgets = (context.applicationContext as ShelfmarkApp).widgets
        widgets.load()
        provideContent {
            val seen by widgets.seen.collectAsState()
            LaunchedEffect(widgets) { widgets.freshen() }
            seen?.let { Content(it) }
        }
    }

    @Composable
    abstract fun Content(seen: Seen)
}

@Composable
private fun SmallBook(
    book: Started,
    seen: Seen,
) = Panel(seen.glimpse.appearance, book.link) { colors ->
    Column(GlanceModifier.fillMaxSize(), Alignment.Top, Alignment.CenterHorizontally) {
        Cover(seen.cover, GlanceModifier.fillMaxWidth().defaultWeight())
        Line(book.entry.title, colors.ink, 13.sp, GlanceModifier.fillMaxWidth().padding(top = 6.dp), bold = true, centered = true)
        Progress(book, colors)
        Line(book.text, colors.muted, 12.sp, GlanceModifier.fillMaxWidth(), centered = true)
    }
}

@Composable
private fun WideBook(
    book: Started,
    seen: Seen,
) = Panel(seen.glimpse.appearance, book.link) { colors ->
    val isTall = LocalSize.current.height >= TALL.height
    Row(GlanceModifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
        Cover(seen.cover, GlanceModifier.width(if (isTall) 96.dp else 60.dp).fillMaxHeight())
        Column(GlanceModifier.padding(start = 14.dp).defaultWeight().fillMaxHeight()) {
            Line(book.entry.title, colors.ink, 15.sp, bold = true, lines = if (isTall) 2 else 1)
            Line(book.entry.byline, colors.muted, 12.sp)
            Spacer(GlanceModifier.defaultWeight())
            Progress(book, colors)
            Line(seen.glimpse.detail.orEmpty(), colors.muted, 12.sp)
            if (isTall) {
                val today = seen.glimpse.days.first()
                val text = LocalContext.current.getString(R.string.widget_today, today.time)
                Row(
                    GlanceModifier.fillMaxWidth().padding(top = 10.dp).clickable(open(LocalContext.current, INSIGHTS)),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (today.goal > 0) {
                        Ring(today, 22.dp, colors)
                        Spacer(GlanceModifier.width(8.dp))
                    }
                    Line(listOfNotNull(text, today.row).joinToString(" · "), colors.ink, 12.sp, bold = true)
                }
            }
        }
    }
}

@Composable
private fun Today(glimpse: Glimpse) =
    Panel(glimpse.appearance, INSIGHTS) { colors ->
        val today = glimpse.days.first()
        val isRoomy = LocalSize.current.height >= SQUARE.height
        Column(GlanceModifier.fillMaxSize()) {
            Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Line(LocalContext.current.getString(R.string.today), colors.muted, 13.sp, GlanceModifier.defaultWeight())
                if (today.goal > 0) Ring(today, if (isRoomy) 36.dp else 24.dp, colors)
            }
            Spacer(GlanceModifier.defaultWeight())
            Line(today.time, colors.ink, if (isRoomy) 22.sp else 17.sp, bold = true)
            today.aim?.let { Line(it, colors.muted, 12.sp) }
            today.row?.let { Line(it, colors.accent, 12.sp, GlanceModifier.padding(top = 2.dp), bold = true) }
        }
    }

@Composable
private fun Hint(
    @StringRes text: Int,
    seen: Seen,
) = Panel(seen.glimpse.appearance, null) { colors ->
    Box(GlanceModifier.fillMaxSize(), Alignment.Center) {
        Line(LocalContext.current.getString(text), colors.ink, 13.sp, centered = true, lines = 4)
    }
}

@Composable
private fun Panel(
    appearance: Appearance,
    link: String?,
    content: @Composable (Colors) -> Unit,
) {
    val colors = remember(appearance) { Colors(appearance) }
    Box(
        GlanceModifier
            .fillMaxSize()
            .appWidgetBackground()
            .background(ImageProvider(R.drawable.widget), colorFilter = ColorFilter.tint(colors.surface))
            .clickable(open(LocalContext.current, link))
            .padding(14.dp),
    ) { content(colors) }
}

@Composable
private fun Line(
    text: String,
    color: ColorProvider,
    size: TextUnit,
    modifier: GlanceModifier = GlanceModifier,
    bold: Boolean = false,
    centered: Boolean = false,
    lines: Int = 1,
) = Text(
    text,
    modifier,
    TextStyle(color, size, if (bold) FontWeight.Bold else null, textAlign = if (centered) TextAlign.Center else null),
    lines,
)

@Composable
private fun Cover(
    cover: Bitmap?,
    modifier: GlanceModifier,
) {
    if (cover != null) Image(ImageProvider(cover), null, modifier, ContentScale.Fit)
}

@Composable
private fun Progress(
    book: Started,
    colors: Colors,
) = LinearProgressIndicator(
    book.fraction.toFloat(),
    GlanceModifier.fillMaxWidth().padding(vertical = 5.dp).height(14.dp),
    colors.accent,
    colors.line,
)

@Composable
private fun Ring(
    today: Tally,
    size: Dp,
    colors: Colors,
) = Box(contentAlignment = Alignment.Center) {
    Image(ImageProvider(ring(1f)), null, GlanceModifier.size(size), colorFilter = ColorFilter.tint(colors.line))
    if (today.part > 0f) {
        Image(ImageProvider(ring(today.part)), null, GlanceModifier.size(size), colorFilter = ColorFilter.tint(colors.accent))
    }
    if (today.part == 1f) {
        Image(ImageProvider(R.drawable.ic_check), null, GlanceModifier.size(size / 2), colorFilter = ColorFilter.tint(colors.accent))
    }
}

private class Colors(
    appearance: Appearance,
) {
    private val day = if (appearance.brightness == Brightness.Dark) appearance.theme.dark else appearance.theme.light
    private val night = if (appearance.brightness == Brightness.Light) appearance.theme.light else appearance.theme.dark
    val surface = pick { it.surface }
    val ink = pick { it.ink }
    val muted = pick { it.muted }
    val line = pick { it.line }
    val accent = pick { it.accent }

    private fun pick(color: (Palette) -> Long) = ColorProvider(day = Color(color(day)), night = Color(color(night)))
}

private val Started.link get() = "$SCHEME://${if (listens) LISTEN else READ}/${entry.id}"

private fun open(
    context: Context,
    link: String?,
) = actionStartActivity(Intent(Intent.ACTION_VIEW, link?.toUri(), context, MainActivity::class.java))

private fun draw(
    entry: Entry,
    file: String?,
): Bitmap {
    val height = COVER * 3 / 2
    val bitmap = createBitmap(COVER.toInt(), height.toInt())
    val canvas = Canvas(bitmap)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    paint.color = entry.paint.toInt()
    canvas.drawRoundRect(0f, 0f, COVER, height, COVER / 12, COVER / 12, paint)
    val picture = file?.let(BitmapFactory::decodeFile)?.takeIf { it.width > 1 } ?: return bitmap
    val scales = listOf(COVER / picture.width, height / picture.height)
    val scale = if (entry.isAudiobook) scales.min() else scales.max()
    val left = (COVER - picture.width * scale) / 2
    val top = (height - picture.height * scale) / 2
    paint.xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_ATOP)
    canvas.drawBitmap(picture, null, RectF(left, top, COVER - left, height - top), paint)
    return bitmap
}

private fun ring(part: Float): Bitmap {
    val bitmap = createBitmap(RING.toInt(), RING.toInt())
    val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    paint.style = Paint.Style.STROKE
    paint.strokeCap = Paint.Cap.ROUND
    paint.strokeWidth = RING / 7
    val edge = paint.strokeWidth / 2
    Canvas(bitmap).drawArc(edge, edge, RING - edge, RING - edge, -90f, 360 * part, false, paint)
    return bitmap
}
