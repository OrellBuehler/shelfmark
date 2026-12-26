package app.shelfmark.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.shelfmark.library.AudioChapter
import app.shelfmark.library.Catalog
import app.shelfmark.library.Marking
import app.shelfmark.library.Player
import app.shelfmark.library.Playing
import app.shelfmark.library.clock
import app.shelfmark.library.duration
import kotlin.math.roundToInt

private val naps = listOf(10, 15, 30, 45, 60)

@Composable
fun MiniPlayer(
    player: Player,
    onOpen: () -> Unit,
) {
    val playing by player.playing.collectAsState()
    val problem by player.problem.collectAsState()
    val now = playing
    if (now == null && problem == null) return
    Surface(color = MaterialTheme.colorScheme.secondaryContainer) {
        Column {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(enabled = now != null, onClickLabel = stringResource(R.string.show_player), onClick = onOpen)
                    .padding(16.dp, 8.dp, 4.dp, 8.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                if (now == null) {
                    Text(stringResource(R.string.cannot_play), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                    IconButton(player::dismiss) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.close)) }
                } else {
                    Cover(now.entry, Modifier.width(32.dp), titled = false)
                    Column(Modifier.weight(1f)) {
                        Text(now.entry.title, overflow = TextOverflow.Ellipsis, maxLines = 1, style = MaterialTheme.typography.titleSmall)
                        Text(
                            now.section?.title ?: now.entry.byline,
                            overflow = TextOverflow.Ellipsis,
                            maxLines = 1,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    if (now.plays || now.loads) {
                        Skip(R.drawable.ic_skip_back, R.string.back_15, "15", 28.dp, player::back)
                    } else {
                        IconButton(player::close) {
                            Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.stop_listening))
                        }
                    }
                    IconButton(player::toggle) { PlayIcon(now, 28.dp) }
                }
            }
            if (now != null) LinearProgressIndicator({ now.fraction.toFloat() }, Modifier.fillMaxWidth().height(2.dp))
        }
    }
}

@Composable
private fun PlayIcon(
    now: Playing,
    size: Dp,
) = if (now.loads) {
    CircularProgressIndicator(Modifier.size(size - 4.dp), strokeWidth = 2.dp)
} else {
    Icon(
        painterResource(if (now.plays) R.drawable.ic_pause else R.drawable.ic_play),
        stringResource(if (now.plays) R.string.pause else R.string.play),
        Modifier.size(size),
    )
}

@Composable
private fun Skip(
    icon: Int,
    label: Int,
    seconds: String,
    size: Dp,
    onClick: () -> Unit,
) = IconButton(onClick, Modifier.size(size + 20.dp)) {
    Box(contentAlignment = Alignment.Center) {
        Icon(painterResource(icon), stringResource(label), Modifier.size(size))
        Text(
            seconds,
            Modifier.padding(top = size / 12),
            fontSize = MaterialTheme.typography.labelSmall.fontSize * (size / 36.dp),
            fontWeight = FontWeight.Bold,
        )
    }
}

@Composable
fun PlayerScreen(
    catalog: Catalog,
    now: Playing,
    onClose: () -> Unit,
) {
    val player = catalog.player
    val marks by catalog.marks.collectAsState()
    val bookmarks = marks[now.book].orEmpty()
    var chooses by remember { mutableStateOf(false) }
    var returns by remember { mutableStateOf(false) }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(Modifier.safeDrawingPadding().padding(24.dp, 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Row(Modifier.fillMaxWidth()) {
                IconButton(onClose) { Icon(painterResource(R.drawable.ic_down), stringResource(R.string.close)) }
                Spacer(Modifier.weight(1f))
                IconButton({ returns = true }) {
                    Icon(
                        painterResource(if (bookmarks.isEmpty()) R.drawable.ic_bookmark else R.drawable.ic_bookmarked),
                        stringResource(R.string.bookmarks),
                    )
                }
                if (now.sections.isNotEmpty()) {
                    IconButton({ chooses = true }) { Icon(painterResource(R.drawable.ic_contents), stringResource(R.string.contents)) }
                }
            }
            Box(Modifier.weight(1f).padding(vertical = 16.dp), Alignment.Center) {
                Cover(now.entry, Modifier.heightIn(max = 400.dp).shadow(12.dp, RoundedCornerShape(8.dp)), 800)
            }
            Text(
                now.entry.title,
                overflow = TextOverflow.Ellipsis,
                maxLines = 2,
                style = MaterialTheme.typography.titleLarge,
                textAlign = TextAlign.Center,
            )
            Text(now.section?.title ?: now.entry.byline, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            Place(player, now)
            Row(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                if (now.sections.isNotEmpty()) {
                    IconButton(player::previousSection) {
                        Icon(painterResource(R.drawable.ic_chapter_back), stringResource(R.string.previous_chapter))
                    }
                }
                Skip(R.drawable.ic_skip_back, R.string.back_15, "15", 40.dp, player::back)
                FilledIconButton(player::toggle, Modifier.size(72.dp)) { PlayIcon(now, 40.dp) }
                Skip(R.drawable.ic_skip_forward, R.string.forward_30, "30", 40.dp, player::forward)
                if (now.sections.isNotEmpty()) {
                    IconButton(player::nextSection) {
                        Icon(painterResource(R.drawable.ic_chapter_next), stringResource(R.string.next_chapter))
                    }
                }
            }
            Row(Modifier.widthIn(max = 480.dp).fillMaxWidth(), Arrangement.SpaceEvenly) {
                SpeedMenu(now.speed, player.speeds, player::setSpeed)
                Nap(player, now)
            }
        }
    }
    if (chooses) {
        Sections(now, onDismiss = { chooses = false }) {
            player.seek(it.start)
            chooses = false
        }
    }
    if (returns) {
        Bookmarks(
            now,
            bookmarks,
            onDismiss = { returns = false },
            onAdd = { catalog.mark(now.book, now.here, null) },
            onRemove = catalog::remove,
        ) {
            player.seek(it)
            returns = false
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Place(
    player: Player,
    now: Playing,
) {
    val start = now.section?.start ?: 0
    val end = now.section?.end ?: now.duration
    val length = maxOf(1, end - start)
    val state = remember { SliderState() }
    var drags by remember { mutableStateOf(false) }
    if (!drags) state.value = ((now.position - start).toFloat() / length).coerceIn(0f, 1f)
    val label = stringResource(if (now.section == null) R.string.place else R.string.place_in_chapter)
    val at = (state.value * length).toLong()
    Column(Modifier.widthIn(max = 480.dp).fillMaxWidth().padding(top = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Slider(
            state = state,
            onValueChange = {
                state.value = it
                drags = true
            },
            onValueChangeFinished = {
                player.seek(start + (state.value * length).toLong())
                drags = false
            },
            modifier = Modifier.semantics { contentDescription = label },
        )
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
            val muted = MaterialTheme.colorScheme.onSurfaceVariant
            val style = MaterialTheme.typography.labelMedium
            Text(clock(at), color = muted, style = style)
            Text(
                stringResource(R.string.left_at, duration(now.left / 1000), (now.fraction * 100).roundToInt()),
                color = muted,
                style = style,
            )
            Text("-" + clock(length - at), color = muted, style = style)
        }
    }
}

private fun Float.label() = toString().removeSuffix(".0") + "×"

@Composable
fun SpeedMenu(
    now: Float,
    speeds: List<Float>,
    onSpeed: (Float) -> Unit,
) {
    var chooses by remember { mutableStateOf(false) }
    val label = stringResource(R.string.speed)
    Box {
        TextButton({ chooses = true }, Modifier.semantics { contentDescription = "$label ${now.label()}" }) {
            Text(now.label(), style = MaterialTheme.typography.titleMedium)
        }
        DropdownMenu(chooses, onDismissRequest = { chooses = false }) {
            speeds.forEach { speed ->
                DropdownMenuItem(
                    text = { Text(speed.label()) },
                    onClick = {
                        chooses = false
                        onSpeed(speed)
                    },
                    trailingIcon = { if (speed == now) Icon(painterResource(R.drawable.ic_check), null) },
                )
            }
        }
    }
}

@Composable
private fun Nap(
    player: Player,
    now: Playing,
) {
    var chooses by remember { mutableStateOf(false) }
    val choose = { action: () -> Unit ->
        chooses = false
        action()
    }
    Box {
        TextButton({ chooses = true }) {
            Icon(painterResource(R.drawable.ic_sleep), stringResource(R.string.sleep_timer), Modifier.size(22.dp))
            now.sleep?.let { sleep ->
                Spacer(Modifier.width(6.dp))
                Text(sleep.minutes?.let { stringResource(R.string.minutes, it) } ?: stringResource(R.string.end_of_chapter))
            }
        }
        DropdownMenu(chooses, onDismissRequest = { chooses = false }) {
            if (now.sleep != null) {
                DropdownMenuItem({ Text(stringResource(R.string.timer_off)) }, { choose { player.sleepIn(null) } })
            }
            if (now.section != null) {
                DropdownMenuItem({ Text(stringResource(R.string.end_of_chapter)) }, { choose(player::sleepAtEnd) })
            }
            naps.forEach { minutes ->
                DropdownMenuItem({ Text(stringResource(R.string.minutes, minutes)) }, { choose { player.sleepIn(minutes) } })
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Bookmarks(
    now: Playing,
    marks: List<Marking>,
    onDismiss: () -> Unit,
    onAdd: () -> Unit,
    onRemove: (Marking) -> Unit,
    onChoose: (Long) -> Unit,
) {
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        LazyColumn {
            item {
                ListItem(
                    onClick = onAdd,
                    leadingContent = { Icon(painterResource(R.drawable.ic_add), null) },
                    trailingContent = { Text(clock(now.position)) },
                ) { Text(stringResource(R.string.add_bookmark)) }
            }
            items(marks, { it.id }) { mark ->
                val at = mark.position ?: 0
                ListItem(
                    onClick = { onChoose(at) },
                    supportingContent = { Text(clock(at)) },
                    trailingContent = {
                        IconButton({ onRemove(mark) }) {
                            Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.remove_bookmark_at, clock(at)))
                        }
                    },
                ) { Text(mark.title, overflow = TextOverflow.Ellipsis, maxLines = 2) }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Sections(
    now: Playing,
    onDismiss: () -> Unit,
    onChoose: (AudioChapter) -> Unit,
) {
    val list = rememberLazyListState(maxOf(0, (now.section?.index ?: 0) - 3))
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        LazyColumn(state = list) {
            items(now.sections, { it.index }) { section ->
                val current = section.index == now.section?.index
                ListItem(onClick = { onChoose(section) }, trailingContent = { Text(clock(section.start)) }) {
                    Text(section.title, fontWeight = if (current) FontWeight.Bold else null)
                }
            }
        }
    }
}
