package app.shelfmark.android

import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Bar
import app.shelfmark.library.Goal
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.util.Locale

@Composable
fun Ring(
    goal: Goal,
    size: Dp,
) = Box(Modifier.size(size), Alignment.Center) {
    CircularProgressIndicator(
        { goal.part },
        Modifier.fillMaxSize().clearAndSetSemantics {},
        MaterialTheme.colorScheme.primary,
        size / 9,
        MaterialTheme.colorScheme.outlineVariant,
        gapSize = 0.dp,
    )
    if (goal.isReached) {
        Icon(painterResource(R.drawable.ic_check), stringResource(R.string.day_reached), tint = MaterialTheme.colorScheme.primary)
    }
}

@Composable
fun Bars(
    bars: List<Bar>,
    height: Dp,
    label: (Int, Bar) -> String,
    pages: Boolean = false,
    goal: Long = 0,
    chosen: Bar? = null,
    describe: (@Composable (Bar) -> String)? = null,
    onChoose: (Bar) -> Unit = {},
) {
    val value = { bar: Bar -> if (pages) bar.pages else bar.total }
    val most = maxOf(bars.maxOf(value), goal).coerceAtLeast(1)
    val line = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier.height(height).drawBehind {
            if (goal == 0L) return@drawBehind
            val y = size.height * (1 - goal.toFloat() / most)
            val dashes = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx()))
            drawLine(line, Offset(0f, y), Offset(size.width, y), 1.dp.toPx(), pathEffect = dashes)
        },
    ) {
        bars.forEach { bar ->
            val text = describe?.invoke(bar)
            val select =
                if (text == null) {
                    Modifier
                } else {
                    Modifier
                        .selectable(bar == chosen, enabled = !bar.isAhead) { onChoose(bar) }
                        .clearAndSetSemantics { contentDescription = text }
                }
            Box(Modifier.weight(1f).fillMaxHeight().then(select), Alignment.BottomCenter) {
                if (value(bar) > 0) {
                    val color = if (chosen == null || bar == chosen) MaterialTheme.colorScheme.primary else faded()
                    Column(
                        Modifier
                            .padding(horizontal = if (bars.size > 12) 1.dp else 4.dp)
                            .widthIn(max = 28.dp)
                            .fillMaxWidth()
                            .fillMaxHeight((value(bar).toFloat() / most).coerceAtLeast(0.03f))
                            .clip(RoundedCornerShape(topStart = 4.dp, topEnd = 4.dp)),
                        Arrangement.spacedBy(2.dp),
                    ) {
                        val listened = if (pages) 0 else bar.listened
                        if (listened > 0) Box(Modifier.weight(listened.toFloat()).fillMaxWidth().background(stripes(color)))
                        if (value(bar) > listened) {
                            Box(Modifier.weight((value(bar) - listened).toFloat()).fillMaxWidth().background(color))
                        }
                    }
                }
            }
        }
    }
    HorizontalDivider()
    Row(Modifier.padding(top = 4.dp).clearAndSetSemantics {}) {
        bars.forEachIndexed { index, bar ->
            Text(
                label(index, bar),
                Modifier.weight(1f),
                MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                softWrap = false,
                overflow = TextOverflow.Visible,
                style = MaterialTheme.typography.labelSmall,
            )
        }
    }
}

@Composable
fun faded() = MaterialTheme.colorScheme.run { primary.copy(alpha = 0.45f).compositeOver(surface) }

@Composable
fun Dot(
    color: Color,
    modifier: Modifier = Modifier,
) = Box(modifier.size(5.dp).background(color, CircleShape))

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ListenedLegend() {
    val sign = Modifier.size(12.dp).clip(RoundedCornerShape(3.dp))
    FlowRow(Modifier.padding(top = 10.dp).clearAndSetSemantics {}, Arrangement.spacedBy(16.dp)) {
        LegendEntry(R.string.day_read) { Box(sign.background(MaterialTheme.colorScheme.primary)) }
        LegendEntry(R.string.listened) { Box(sign.background(stripes(MaterialTheme.colorScheme.primary))) }
    }
}

@Composable
fun LegendEntry(
    text: Int,
    sign: @Composable () -> Unit,
) = Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
    sign()
    Muted(stringResource(text))
}

@Composable
private fun stripes(color: Color): Brush {
    val end = with(LocalDensity.current) { 4.dp.toPx() }
    val light = color.copy(alpha = 0.35f)
    return Brush.linearGradient(
        0f to color,
        0.5f to color,
        0.5f to light,
        1f to light,
        start = Offset.Zero,
        end = Offset(end, end),
        tileMode = TileMode.Repeated,
    )
}

fun Long.date(parts: String): String {
    val pattern = DateFormat.getBestDateTimePattern(Locale.getDefault(), parts)
    return LocalDate.ofEpochDay(this).format(DateTimeFormatter.ofPattern(pattern))
}

fun Long.weekday(): String = LocalDate.ofEpochDay(this).dayOfWeek.getDisplayName(TextStyle.NARROW, Locale.getDefault())
