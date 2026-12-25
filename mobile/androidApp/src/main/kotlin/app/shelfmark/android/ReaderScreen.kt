package app.shelfmark.android

import android.app.TimePickerDialog
import android.text.format.DateFormat
import android.view.Choreographer
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SheetValue
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SliderState
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.shelfmark.library.Catalog
import app.shelfmark.library.Ink
import app.shelfmark.library.Marking
import app.shelfmark.library.Quote
import app.shelfmark.library.Reading
import app.shelfmark.library.Reminder
import app.shelfmark.library.Spot
import app.shelfmark.library.Status
import app.shelfmark.library.bookmark
import app.shelfmark.reader.Align
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Engine
import app.shelfmark.reader.FrameMeter
import app.shelfmark.reader.Lines
import app.shelfmark.reader.Look
import app.shelfmark.reader.Margins
import app.shelfmark.reader.Night
import app.shelfmark.reader.PageTurnReport
import app.shelfmark.reader.PageTurnTest
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Place
import app.shelfmark.reader.Typeface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.DecimalFormat
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import kotlin.math.roundToInt

private const val ALMOST = 0.9999
private const val AWAKE = 300_000L
private val TIMES = listOf(15, 30, 45, 60)
private val PAUSES = listOf(null, 15, 30, 45, 60, 90, 120)

private enum class Sheet { Contents, Look, Timer }

@Composable
fun ReaderScreen(
    activity: MainActivity,
    catalog: Catalog,
    library: Library,
    open: OpenBook,
    onReopen: () -> Unit,
    onClose: () -> Unit,
) {
    val book = open.book
    val scope = rememberCoroutineScope()
    val meter = remember { FrameMeter() }
    var chosen by remember { mutableStateOf(library.shelf.look()) }
    val minute by produceState(minuteOfDay()) {
        while (true) {
            delay(30_000)
            value = minuteOfDay()
        }
    }
    val look = chosen.shown(LocalDark.current, minute)
    val opened = remember { catalog.spots.value[book.id] }
    val reading = remember { catalog.reading(book.id).also { if (open is SheetBook) it.count(open.sheets.count) } }
    val messages = remember { SnackbarHostState() }
    var known by remember { mutableStateOf(opened) }
    var place by remember { mutableStateOf(opened?.place) }
    var engine by remember { mutableStateOf<Pages?>(null) }
    var controls by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<Sheet?>(null) }
    var testing by remember { mutableStateOf(false) }
    var back by remember { mutableStateOf<Place?>(null) }
    val finder = remember { Finder() }
    val entry by remember { catalog.entry(book.id) }.collectAsState(null)
    val all by catalog.marks.collectAsState()
    val marks = all[book.id].orEmpty()
    var end by remember { mutableStateOf<Place?>(null) }
    var editing by remember { mutableStateOf<String?>(null) }
    var sharing by remember { mutableStateOf<String?>(null) }
    var reminder by remember { mutableStateOf<Reminder?>(null) }
    var paging by remember { mutableStateOf<Int?>(null) }
    var skipped by remember { mutableStateOf(reading.skipped) }
    var finished by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<Result<PageTurnReport>?>(null) }

    val aloud = engine?.aloud
    val speech by remember(aloud) { aloud?.speech ?: MutableStateFlow(Speech.Off) }.collectAsState()

    BackHandler(onBack = onClose)
    SystemBars(activity, visible = controls)
    Frames(activity, meter, running = testing)

    val continuedOn = stringResource(R.string.continued)
    val finishedLabel = stringResource(R.string.finished)
    val readLabel = stringResource(R.string.mark_as_read)
    val backLabel = stringResource(R.string.go_back)
    val noVoice = stringResource(R.string.no_voice)
    val timeUp = reminder?.minutes?.let { pluralStringResource(R.plurals.time_up, it, it) } ?: stringResource(R.string.chapter_over)

    fun jump(go: (Pages) -> Unit) {
        reading.leave()
        back = reading.back
        engine?.let(go)
    }

    fun goBack(to: Place) {
        reading.choose(to)
        back = null
        engine?.goTo(to)
    }

    suspend fun tell(
        spot: Spot,
        back: Place?,
    ) {
        val answer =
            messages.showSnackbar(
                continuedOn.format(spot.device),
                backLabel.takeIf { back != null },
                duration = SnackbarDuration.Long,
            )
        if (answer == SnackbarResult.ActionPerformed && back != null) goBack(back)
    }

    LaunchedEffect(look) { engine?.apply(look) }
    LaunchedEffect(engine, marks) { engine?.draw(marks) }
    LaunchedEffect(engine, place) {
        end = engine?.pageEnd()
        val pages = engine?.takeIf { !testing } ?: return@LaunchedEffect
        val last = end ?: return@LaunchedEffect
        if (last.progression > ALMOST && pages.isInLastSection() || reading.isOver(pages.chapters, last.totalProgression)) finished = true
    }
    val lifecycle = LocalLifecycleOwner.current
    val waits = controls || sheet != null || testing || editing != null || sharing != null || engine?.selected != null
    LaunchedEffect(paging, place, waits) {
        val seconds = paging?.takeIf { !waits } ?: return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                delay(seconds * 1_000L)
                engine?.turn(true)
            }
        }
    }
    LaunchedEffect(aloud) {
        val voice = aloud ?: return@LaunchedEffect
        voice.speed = catalog.voiceSpeed.value
        launch { voice.failures.collect { scope.launch { messages.showSnackbar(noVoice, duration = SnackbarDuration.Long) } } }
        launch {
            voice.speech.collect {
                if (it == Speech.Playing) {
                    catalog.player.close()
                    paging = null
                    reading.resume()
                } else if (!lifecycle.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
                    reading.pause()
                    catalog.send()
                }
            }
        }
        library.voice.follow(voice, book)
    }
    DisposableEffect(Unit) {
        onDispose {
            engine?.aloud?.close()
            reading.pause()
        }
    }
    val view = LocalView.current
    LaunchedEffect(if (speech == Speech.Playing) speech else place) {
        view.keepScreenOn = true
        delay(AWAKE)
        view.keepScreenOn = false
    }
    DisposableEffect(Unit) { onDispose { view.keepScreenOn = false } }
    LaunchedEffect(finished) {
        if (finished) paging = null
        val done = entry?.takeIf { finished && it.state != Status.Read } ?: return@LaunchedEffect
        val answer = messages.showSnackbar(finishedLabel, readLabel, duration = SnackbarDuration.Long, withDismissAction = true)
        if (answer == SnackbarResult.ActionPerformed) catalog.setStatus(done, Status.Read)
    }
    LaunchedEffect(engine?.selected != null) { if (engine?.selected != null) controls = false }
    LaunchedEffect(reminder) {
        if (reminder == null) return@LaunchedEffect
        while (!reading.isTimeUp()) delay(1_000)
        reading.forgetReminder()
        paging = null
        engine?.aloud?.pause()
        val text = timeUp
        scope.launch { messages.showSnackbar(text, duration = SnackbarDuration.Long) }
        reminder = null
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
            if (engine?.aloud?.speech?.value != Speech.Playing) reading.pause()
            catalog.send()
        }
    }

    Box(Modifier.fillMaxSize().background(Color(look.paper.background))) {
        val onEngine = { opened: Pages -> engine = opened }
        val onPlace = { reached: Place ->
            place = reached
            if (!testing) reading.reached(reached)
            back = reading.back
        }
        val onMiddleTap = {
            engine?.clearFound()
            controls = !controls
        }
        val onMark = { id: String -> editing = id }
        when (open) {
            is ReadiumBook -> ReadiumPages(activity, open.publication, place, look, onEngine, onPlace, onMiddleTap, onMark)
            is RustBook -> RustPages(open.reader, place, look, onEngine, onPlace, onMiddleTap, onMark)
            is SheetBook -> SheetPages(open, place, look, onEngine, onPlace, onMiddleTap)
        }
        AnimatedVisibility(controls && !testing, Modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
            val bookmark = place?.let { marks.bookmark(it, end?.progression ?: 0.0) }
            TopControls(
                title = book.title,
                reminds = reminder != null || paging != null,
                bookmarked = bookmark != null,
                onBookmark = {
                    val here = place
                    if (bookmark != null) {
                        catalog.remove(bookmark)
                    } else if (here != null) {
                        val chapter = reading.outlook(engine?.chapters.orEmpty(), here.totalProgression).chapter?.title
                        catalog.mark(book.id, Quote(here, "", "", "", chapter), null)
                    }
                },
                onClose = onClose,
                onSheet = { sheet = it },
            )
        }
        engine?.selected?.let { selected ->
            val mark = { ink: Ink ->
                engine?.clearSelection()
                catalog.mark(book.id, selected.quote, ink)
            }
            SelectionBar(
                selected = selected,
                entry = entry,
                onInk = { mark(it) },
                onNote = { editing = mark(catalog.ink) },
                onShare = {
                    engine?.clearSelection()
                    sharing = selected.quote.text
                },
                onLookUp = { catalog.lookedUp(book.id, selected.quote) },
                onDone = { engine?.clearSelection() },
                modifier =
                    Modifier
                        .align(if (selected.isLow) Alignment.TopCenter else Alignment.BottomCenter)
                        .safeDrawingPadding()
                        .padding(16.dp),
            )
        }
        Column(Modifier.align(Alignment.BottomCenter)) {
            SnackbarHost(messages, if (controls) Modifier else Modifier.navigationBarsPadding())
            AnimatedVisibility(controls && !testing, enter = fadeIn(), exit = fadeOut()) {
                BottomControls(open, look, place, engine?.chapters.orEmpty(), marks, reading, skipped, back, ::goBack, {
                    jump { pages -> pages.goTo(it) }
                }) {
                    if (aloud != null) VoiceBar(catalog, aloud, speech)
                }
            }
        }
    }

    when (sheet) {
        Sheet.Contents -> {
            val pages = engine ?: return
            val current = reading.outlook(pages.chapters, place?.totalProgression ?: 0.0).chapter
            val leave = { go: (Pages) -> Unit ->
                jump(go)
                sheet = null
                controls = false
            }
            ContentsSheet(
                pages = pages,
                current = current,
                finder = finder,
                reading = reading,
                onSkip = { skipped = reading.skipped },
                onDismiss = { sheet = null },
                onOpen = { leave { pages -> pages.goTo(it) } },
                onShow = { leave { pages -> pages.show(it) } },
            ) {
                MarksList(
                    marks = marks,
                    entry = entry,
                    pageAt = reading::page,
                    onOpen = { mark -> mark.place?.let { place -> leave { pages -> pages.goTo(place) } } },
                    onEdit = { editing = it.id },
                )
            }
        }

        Sheet.Look -> {
            val test = {
                sheet = null
                testing = true
                aloud?.stop()
                reading.pause()
                scope.launch {
                    val report = engine?.let { PageTurnTest(it, meter).run() }
                    result = if (report == null) Result.failure(IllegalStateException()) else Result.success(report)
                    testing = false
                    reading.resume()
                }
                Unit
            }
            LookSheet(chosen, open !is SheetBook, onDismiss = { sheet = null }, onTest = test) {
                val switched = it.engine != chosen.engine
                chosen = it
                if (switched) sheet = null
                scope.launch {
                    withContext(Dispatchers.IO) { library.shelf.saveLook(it) }
                    if (switched) onReopen()
                }
            }
        }

        Sheet.Timer -> {
            val turn = { seconds: Int? ->
                paging = seconds
                if (seconds != null) aloud?.stop()
                sheet = null
                controls = controls && seconds == null
            }
            TimerSheet(reminder, paging, onDismiss = { sheet = null }, onTurn = turn) { minutes ->
                when (minutes) {
                    null -> reading.forgetReminder()
                    0 -> reading.remindAfterChapter(engine?.chapters.orEmpty())
                    else -> reading.remind(minutes)
                }
                reminder = reading.reminder
                sheet = null
            }
        }

        null -> {}
    }
    marks.find { it.id == editing }?.let { MarkSheet(catalog, entry, it, onDismiss = { editing = null }) }
    sharing?.let { text -> entry?.let { ShareSheet(text, it, onDismiss = { sharing = null }) } }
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
    reminds: Boolean,
    bookmarked: Boolean,
    onBookmark: () -> Unit,
    onClose: () -> Unit,
    onSheet: (Sheet) -> Unit,
) {
    TopAppBar(
        title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium) },
        navigationIcon = { Action(R.drawable.ic_back, R.string.back, onClick = onClose) },
        actions = {
            val color = if (reminds) MaterialTheme.colorScheme.primary else LocalContentColor.current
            if (bookmarked) {
                Action(R.drawable.ic_bookmarked, R.string.remove_bookmark, MaterialTheme.colorScheme.primary, onBookmark)
            } else {
                Action(R.drawable.ic_bookmark, R.string.bookmark, onClick = onBookmark)
            }
            Action(R.drawable.ic_timer, R.string.timer, color) { onSheet(Sheet.Timer) }
            Action(R.drawable.ic_look, R.string.look) { onSheet(Sheet.Look) }
            Action(R.drawable.ic_contents, R.string.contents) { onSheet(Sheet.Contents) }
        },
    )
}

@Composable
private fun Action(
    icon: Int,
    label: Int,
    color: Color = LocalContentColor.current,
    onClick: () -> Unit,
) {
    IconButton(onClick) { Icon(painterResource(icon), stringResource(label), tint = color) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BottomControls(
    open: OpenBook,
    look: Look,
    place: Place?,
    chapters: List<Chapter>,
    marks: List<Marking>,
    reading: Reading,
    skipped: Set<String>,
    back: Place?,
    onBack: (Place) -> Unit,
    onJump: (Double) -> Unit,
    voice: @Composable () -> Unit,
) {
    var sliding by remember(place) { mutableStateOf<Double?>(null) }
    var skims by remember { mutableStateOf(false) }
    val state = remember(place) { SliderState((place?.totalProgression ?: 0.0).toFloat()) }
    val progress = sliding ?: place?.totalProgression ?: 0.0
    val outlook = remember(progress, chapters, skipped) { reading.outlook(chapters, progress) }
    val here = percent(progress)
    val mark = MaterialTheme.colorScheme.surface
    val ribbon = MaterialTheme.colorScheme.onSurface
    val label = stringResource(R.string.place)
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        val at = sliding.takeIf { skims }
        val above = Modifier.padding(bottom = 16.dp)
        if (open is SheetBook) SheetPreview(open, look, at, above) else PagePreview(open.book.path, look, at, above)
        Surface(Modifier.fillMaxWidth()) {
            Column(Modifier.navigationBarsPadding().padding(horizontal = 16.dp, vertical = 12.dp)) {
                Info(
                    outlook.chapter?.title.orEmpty(),
                    outlook.chapterMinutes?.let { stringResource(R.string.left_in_chapter, duration(it)) },
                )
                Slider(
                    state = state,
                    onValueChange = {
                        state.value = it
                        sliding = it.toDouble()
                        skims = true
                    },
                    onValueChangeFinished = {
                        skims = false
                        sliding?.let(onJump)
                    },
                    modifier = Modifier.semantics { contentDescription = label },
                    track = {
                        SliderDefaults.Track(
                            it,
                            Modifier.drawWithContent {
                                drawContent()
                                chapters.forEach { chapter ->
                                    val x = (chapter.start?.takeIf { it > 0 && chapter.level == 0 } ?: return@forEach) * size.width
                                    drawLine(mark, Offset(x.toFloat(), 0f), Offset(x.toFloat(), size.height), 2.dp.toPx())
                                }
                                marks.forEach { marking ->
                                    val x = (marking.place?.totalProgression ?: return@forEach) * size.width
                                    val color = marking.ink?.let { Color(it.color) } ?: ribbon
                                    drawCircle(color, 3.dp.toPx(), Offset(x.toFloat(), -8.dp.toPx()))
                                }
                            },
                            drawStopIndicator = null,
                        )
                    },
                )
                Info(
                    outlook.page?.let { stringResource(R.string.page_of, it, outlook.pages ?: it, here) } ?: here,
                    outlook.bookMinutes?.let { stringResource(R.string.left_in_book, duration(it)) },
                )
                voice()
                if (back != null) {
                    val page = reading.page(back.totalProgression)
                    TextButton({ onBack(back) }) {
                        Text(
                            if (page == null) {
                                stringResource(R.string.back_to, percent(back.totalProgression))
                            } else {
                                stringResource(R.string.back_to_page, page)
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun VoiceBar(
    catalog: Catalog,
    voice: ReadAloud,
    speech: Speech,
) {
    if (speech == Speech.Off) {
        TextButton(voice::play) {
            Icon(painterResource(R.drawable.ic_aloud), null, Modifier.padding(end = 8.dp))
            Text(stringResource(R.string.read_aloud))
        }
        return
    }
    val speed by catalog.voiceSpeed.collectAsState()
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        SpeedMenu(speed, catalog.voiceSpeeds) {
            catalog.setVoiceSpeed(it)
            voice.speed = it
        }
        Action(R.drawable.ic_chapter_back, R.string.previous_sentence, onClick = voice::previous)
        if (speech == Speech.Playing) {
            Action(R.drawable.ic_pause, R.string.pause, onClick = voice::pause)
        } else {
            Action(R.drawable.ic_play, R.string.play, onClick = voice::play)
        }
        Action(R.drawable.ic_chapter_next, R.string.next_sentence, onClick = voice::next)
        Action(R.drawable.ic_stop, R.string.stop_reading, onClick = voice::stop)
    }
}

@Composable
private fun Info(
    start: String,
    end: String?,
) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
        Text(start, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
        if (end != null) Text(end, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
fun percent(progress: Double) = stringResource(R.string.percent, (progress * 100).roundToInt())

@Composable
private fun duration(minutes: Int) =
    when {
        minutes < 60 -> stringResource(R.string.minutes, minutes)
        minutes % 60 == 0 -> stringResource(R.string.hours, minutes / 60)
        else -> stringResource(R.string.hours_and_minutes, minutes / 60, minutes % 60)
    }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TimerSheet(
    reminder: Reminder?,
    paging: Int?,
    onDismiss: () -> Unit,
    onTurn: (Int?) -> Unit,
    onChoose: (Int?) -> Unit,
) {
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        Column(Modifier.padding(bottom = 24.dp)) {
            Text(stringResource(R.string.timer_hint), Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (reminder != null) SheetRow(stringResource(R.string.timer_off)) { onChoose(null) }
            TIMES.forEach { minutes ->
                SheetRow(stringResource(R.string.minutes, minutes), chosen = reminder?.minutes == minutes) { onChoose(minutes) }
            }
            SheetRow(stringResource(R.string.end_of_chapter), chosen = reminder != null && reminder.minutes == null) { onChoose(0) }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Text(stringResource(R.string.paging), Modifier.padding(16.dp, 8.dp))
            FlowRow(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
                PAUSES.forEach { seconds ->
                    val label =
                        when {
                            seconds == null -> stringResource(R.string.off)
                            seconds < 60 -> stringResource(R.string.seconds, seconds)
                            else -> stringResource(R.string.minutes_part, DecimalFormat("#.#").format(seconds / 60.0))
                        }
                    FilterChip(seconds == paging, { onTurn(seconds) }, { Text(label) })
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LookSheet(
    look: Look,
    flows: Boolean,
    onDismiss: () -> Unit,
    onTest: () -> Unit,
    onChange: (Look) -> Unit,
) {
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        LookSettings(look, flows, onTest, onChange)
    }
}

@Composable
private fun LookSettings(
    look: Look,
    flows: Boolean,
    onTest: () -> Unit,
    onChange: (Look) -> Unit,
) {
    Column(
        Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (flows) {
            Setting(R.string.text_size) {
                val smaller = stringResource(R.string.smaller)
                val larger = stringResource(R.string.larger)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedButton({ onChange(look.smaller()) }, Modifier.semantics { contentDescription = smaller }) { Text("−") }
                    Text(stringResource(R.string.percent, (look.size * 100).roundToInt()))
                    OutlinedButton({ onChange(look.larger()) }, Modifier.semantics { contentDescription = larger }) { Text("+") }
                }
            }
        }
        Setting(R.string.paper) {
            Choice(Paper.entries, look.paper, { stringResource(it.label) }) { onChange(look.copy(paper = it)) }
        }
        if (look.paper == Paper.Phone) {
            Setting(R.string.night) {
                Choice(listOf(false, true), look.night != null, { stringResource(if (it) R.string.set_times else R.string.phone) }) {
                    onChange(look.copy(night = if (it) Night() else null))
                }
            }
        }
        look.night?.takeIf { look.paper == Paper.Phone }?.let { night ->
            Row(Modifier.fillMaxWidth(), Arrangement.End) {
                TimeButton(R.string.from, night.from) { onChange(look.copy(night = night.copy(from = it))) }
                TimeButton(R.string.to, night.to) { onChange(look.copy(night = night.copy(to = it))) }
            }
        }
        if (flows) {
            Setting(R.string.font) {
                Choice(Typeface.entries, look.font, { stringResource(it.label) }) { onChange(look.copy(font = it)) }
            }
            Setting(R.string.lines) {
                Choice(Lines.entries, look.lines, { it.height?.toString() ?: stringResource(R.string.as_book) }) {
                    onChange(look.copy(lines = it))
                }
            }
            Setting(R.string.margins) {
                Choice(Margins.entries, look.margins, { stringResource(it.label) }) { onChange(look.copy(margins = it)) }
            }
            Setting(R.string.align) {
                Choice(Align.entries, look.align, { stringResource(it.label) }) { onChange(look.copy(align = it)) }
            }
        }
        Setting(R.string.slide) { Switch(look.slide, { onChange(look.copy(slide = it)) }) }
        if (flows) {
            Setting(R.string.engine) {
                Choice(Engine.entries, look.engine, { it.name }) { onChange(look.copy(engine = it)) }
            }
        }
        TextButton(onTest) { Text(stringResource(R.string.test)) }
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
                contentPadding = PaddingValues(horizontal = 6.dp),
                icon = {},
            ) {
                Text(label(option), maxLines = 1)
            }
        }
    }
}

@Composable
fun TimeButton(
    label: Int,
    minute: Int,
    onChange: (Int) -> Unit,
) {
    val context = LocalContext.current
    val full = DateFormat.is24HourFormat(context)
    val time = LocalTime.of(minute / 60, minute % 60).format(DateTimeFormatter.ofPattern(if (full) "HH:mm" else "h:mm a"))
    TextButton({
        TimePickerDialog(context, { _, hour, rest -> onChange(hour * 60 + rest) }, minute / 60, minute % 60, full).show()
    }) { Text(stringResource(label, time)) }
}

private fun minuteOfDay() = LocalTime.now().toSecondOfDay() / 60

private val Typeface.label
    get() =
        when (this) {
            Typeface.Book -> R.string.as_book
            Typeface.Serif -> R.string.serif
            Typeface.Sans -> R.string.sans
        }

private val Margins.label
    get() =
        when (this) {
            Margins.Narrow -> R.string.narrow
            Margins.Medium -> R.string.medium
            Margins.Wide -> R.string.wide
        }

private val Align.label
    get() =
        when (this) {
            Align.Book -> R.string.as_book
            Align.Left -> R.string.left
            Align.Justify -> R.string.justified
        }

private val Paper.label
    get() =
        when (this) {
            Paper.Phone -> R.string.auto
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
        Text(stringResource(label), style = MaterialTheme.typography.bodyMedium)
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
