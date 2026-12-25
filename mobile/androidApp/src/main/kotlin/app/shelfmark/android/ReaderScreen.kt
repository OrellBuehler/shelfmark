package app.shelfmark.android

import android.view.Choreographer
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.LifecycleStartEffect
import app.shelfmark.library.Catalog
import app.shelfmark.library.Spot
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Engine
import app.shelfmark.reader.FrameMeter
import app.shelfmark.reader.Look
import app.shelfmark.reader.PageTurnReport
import app.shelfmark.reader.PageTurnTest
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.ReaderEngine
import app.shelfmark.reader.Shelf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

private enum class Sheet { Contents, Look }

@Composable
fun ReaderScreen(
    activity: FragmentActivity,
    catalog: Catalog,
    shelf: Shelf,
    open: OpenBook,
    onReopen: () -> Unit,
    onClose: () -> Unit,
) {
    val book = open.book
    val scope = rememberCoroutineScope()
    val meter = remember { FrameMeter() }
    var look by remember { mutableStateOf(shelf.look()) }
    val opened = remember { catalog.spots.value[book.id] }
    val reading = remember { catalog.reading(book.id) }
    val messages = remember { SnackbarHostState() }
    var known by remember { mutableStateOf(opened) }
    var place by remember { mutableStateOf(opened?.place) }
    var engine by remember { mutableStateOf<ReaderEngine?>(null) }
    var controls by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<Sheet?>(null) }
    var testing by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<Result<PageTurnReport>?>(null) }

    BackHandler(onBack = onClose)
    SystemBars(activity, visible = controls)
    Frames(activity, meter, running = testing)

    val continuedOn = stringResource(R.string.continued)
    val goBack = stringResource(R.string.go_back)

    suspend fun tell(
        spot: Spot,
        back: Place?,
    ) {
        val answer =
            messages.showSnackbar(
                continuedOn.format(spot.device),
                goBack.takeIf { back != null },
                duration = SnackbarDuration.Long,
            )
        if (answer != SnackbarResult.ActionPerformed || back == null) return
        reading.choose(back)
        engine?.goTo(back)
    }

    LaunchedEffect(Unit) { if (opened?.device != null) tell(opened, opened.back) }
    LifecycleStartEffect(Unit) {
        reading.resume()
        val check =
            scope.launch {
                val spot = catalog.newer(book.id, known) ?: return@launch
                val back = place
                val pages = snapshotFlow { engine }.filterNotNull().first()
                known = spot
                reading.follow(spot.place)
                pages.goTo(spot.place)
                tell(spot, back)
            }
        onStopOrDispose {
            check.cancel()
            reading.pause()
            catalog.send()
        }
    }

    Box(Modifier.fillMaxSize().background(Color(look.paper.background))) {
        val onEngine = { opened: ReaderEngine -> engine = opened }
        val onPlace = { reached: Place ->
            place = reached
            if (!testing) reading.reached(reached)
        }
        val onMiddleTap = { controls = !controls }
        when (open) {
            is ReadiumBook -> ReadiumPages(activity, open.publication, place, look, onEngine, onPlace, onMiddleTap)
            is RustBook -> RustPages(open.reader, place, look, onEngine, onPlace, onMiddleTap)
        }
        AnimatedVisibility(controls && !testing, Modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
            TopControls(
                title = book.title,
                onClose = onClose,
                onSheet = { sheet = it },
                onTest = {
                    testing = true
                    reading.pause()
                    scope.launch {
                        val report = engine?.let { PageTurnTest(it, meter).run() }
                        result = if (report == null) Result.failure(IllegalStateException()) else Result.success(report)
                        testing = false
                        reading.resume()
                    }
                },
            )
        }
        AnimatedVisibility(controls && !testing, Modifier.align(Alignment.BottomCenter), fadeIn(), fadeOut()) {
            BottomControls(place)
        }
        SnackbarHost(messages, Modifier.align(Alignment.BottomCenter).navigationBarsPadding())
    }

    when (sheet) {
        Sheet.Contents -> {
            ContentsSheet(engine?.chapters.orEmpty(), onDismiss = { sheet = null }) {
                engine?.goTo(it)
                sheet = null
                controls = false
            }
        }

        Sheet.Look -> {
            LookSheet(look, onDismiss = { sheet = null }) {
                val switched = it.engine != look.engine
                look = it
                if (switched) sheet = null else engine?.apply(it)
                scope.launch {
                    withContext(Dispatchers.IO) { shelf.saveLook(it) }
                    if (switched) onReopen()
                }
            }
        }

        null -> {}
    }
    result?.let { ReportDialog(it.getOrNull(), onDismiss = { result = null }) }
}

@Composable
private fun SystemBars(
    activity: FragmentActivity,
    visible: Boolean,
) {
    val bars = remember { WindowCompat.getInsetsController(activity.window, activity.window.decorView) }
    LaunchedEffect(visible) {
        bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (visible) bars.show(WindowInsetsCompat.Type.systemBars()) else bars.hide(WindowInsetsCompat.Type.systemBars())
    }
    DisposableEffect(Unit) { onDispose { bars.show(WindowInsetsCompat.Type.systemBars()) } }
}

@Composable
private fun Frames(
    activity: FragmentActivity,
    meter: FrameMeter,
    running: Boolean,
) {
    DisposableEffect(running) {
        val choreographer = Choreographer.getInstance()
        val interval = 1.0 / activity.window.decorView.display.refreshRate
        val callback =
            object : Choreographer.FrameCallback {
                override fun doFrame(nanoseconds: Long) {
                    meter.frame(nanoseconds / 1e9, interval)
                    choreographer.postFrameCallback(this)
                }
            }
        if (running) choreographer.postFrameCallback(callback)
        onDispose { choreographer.removeFrameCallback(callback) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TopControls(
    title: String,
    onClose: () -> Unit,
    onSheet: (Sheet) -> Unit,
    onTest: () -> Unit,
) {
    TopAppBar(
        title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium) },
        navigationIcon = { Action(R.drawable.ic_back, R.string.back, onClose) },
        actions = {
            Action(R.drawable.ic_test, R.string.test, onTest)
            Action(R.drawable.ic_look, R.string.look) { onSheet(Sheet.Look) }
            Action(R.drawable.ic_contents, R.string.contents) { onSheet(Sheet.Contents) }
        },
    )
}

@Composable
private fun Action(
    icon: Int,
    label: Int,
    onClick: () -> Unit,
) {
    IconButton(onClick) { Icon(painterResource(icon), stringResource(label)) }
}

@Composable
private fun BottomControls(place: Place?) {
    val progress = place?.totalProgression ?: 0.0
    Surface(Modifier.fillMaxWidth()) {
        Row(
            Modifier.navigationBarsPadding().padding(16.dp),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LinearProgressIndicator({ progress.toFloat() }, Modifier.weight(1f))
            Text(stringResource(R.string.percent, (progress * 100).roundToInt()))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ContentsSheet(
    chapters: List<Chapter>,
    onDismiss: () -> Unit,
    onOpen: (Chapter) -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        LazyColumn {
            items(chapters) {
                Text(
                    it.title,
                    Modifier
                        .fillMaxWidth()
                        .clickable { onOpen(it) }
                        .padding(start = (16 + 16 * it.level).dp, end = 16.dp, top = 14.dp, bottom = 14.dp),
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LookSheet(
    look: Look,
    onDismiss: () -> Unit,
    onChange: (Look) -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Setting(R.string.text_size) {
                val smaller = stringResource(R.string.smaller)
                val larger = stringResource(R.string.larger)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedButton({ onChange(look.smaller()) }, Modifier.semantics { contentDescription = smaller }) { Text("−") }
                    Text(stringResource(R.string.percent, (look.size * 100).roundToInt()))
                    OutlinedButton({ onChange(look.larger()) }, Modifier.semantics { contentDescription = larger }) { Text("+") }
                }
            }
            Setting(R.string.paper) {
                Choice(Paper.entries, look.paper, { stringResource(it.label) }) { onChange(look.copy(paper = it)) }
            }
            Setting(R.string.serif) { Switch(look.serif, { onChange(look.copy(serif = it)) }) }
            Setting(R.string.slide) { Switch(look.slide, { onChange(look.copy(slide = it)) }) }
            Setting(R.string.engine) {
                Choice(Engine.entries, look.engine, { it.name }) { onChange(look.copy(engine = it)) }
            }
        }
    }
}

@Composable
private fun <T> Choice(
    options: List<T>,
    chosen: T,
    label: @Composable (T) -> String,
    onChoose: (T) -> Unit,
) {
    SingleChoiceSegmentedButtonRow {
        options.forEachIndexed { index, option ->
            SegmentedButton(
                selected = option == chosen,
                onClick = { if (option != chosen) onChoose(option) },
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
            ) {
                Text(label(option))
            }
        }
    }
}

private val Paper.label
    get() =
        when (this) {
            Paper.Light -> R.string.light
            Paper.Sepia -> R.string.sepia
            Paper.Dark -> R.string.dark
        }

@Composable
private fun Setting(
    label: Int,
    control: @Composable () -> Unit,
) {
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Text(stringResource(label))
        control()
    }
}

@Composable
private fun ReportDialog(
    report: PageTurnReport?,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onDismiss) { Text(stringResource(R.string.close)) } },
        title = { Text(stringResource(R.string.test)) },
        text = {
            if (report == null) {
                Text(stringResource(R.string.test_failed))
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Setting(R.string.turns) { Text("${report.turns}") }
                    Setting(R.string.lost) { Text(report.lostTaps?.toString() ?: stringResource(R.string.not_measured)) }
                    Setting(R.string.turn_time) { Text(stringResource(R.string.milliseconds, report.turnMilliseconds)) }
                    Setting(R.string.missed) { Text(stringResource(R.string.missed_of, report.missedFrames, report.frames)) }
                    Setting(R.string.longest) { Text(stringResource(R.string.milliseconds, report.longestFrameMilliseconds)) }
                }
            }
        },
    )
}
