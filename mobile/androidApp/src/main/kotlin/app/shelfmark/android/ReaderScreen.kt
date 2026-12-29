package app.shelfmark.android

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SliderState
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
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
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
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
import app.shelfmark.reader.Chapter
import app.shelfmark.reader.Footer
import app.shelfmark.reader.Look
import app.shelfmark.reader.Place
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import java.text.DecimalFormat
import java.time.LocalTime
import kotlin.math.abs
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
    onClose: () -> Unit,
) {
    val book = open.book
    val scope = rememberCoroutineScope()
    val settings by catalog.reader.collectAsState()
    val chosen = settings.look
    val minute by produceState(minuteOfDay()) {
        while (true) {
            delay(30_000)
            value = minuteOfDay()
        }
    }
    val look = chosen.shown(LocalDark.current, minute)
    val opened = remember { catalog.spots.value[book.id] }
    val reading =
        remember {
            catalog.reading(book.id).also { reading ->
                if (open is SheetBook) reading.count(open.sheets.count)
                open.at?.let { reading.visit(it.place) }
            }
        }
    val messages = remember { SnackbarHostState() }
    var known by remember { mutableStateOf(opened) }
    var place by remember { mutableStateOf(open.at?.place ?: opened?.place) }
    var engine by remember { mutableStateOf<Pages?>(null) }
    var controls by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<Sheet?>(null) }
    var guides by remember { mutableStateOf(library.shelf.needsGuide) }
    var back by remember { mutableStateOf(reading.back) }
    var flip by remember { mutableStateOf<Flip?>(null) }
    var above by remember { mutableIntStateOf(0) }
    var below by remember { mutableIntStateOf(0) }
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

    val aloud = engine?.aloud
    val speech by remember(aloud) { aloud?.speech ?: MutableStateFlow(Speech.Off) }.collectAsState()

    BackHandler(onBack = onClose)
    BackHandler(flip != null) { flip = null }
    LaunchedEffect(controls) { if (!controls) flip = null }
    LaunchedEffect(look, LocalWindowInfo.current.containerSize) { flip = null }
    DisposableEffect(flip) {
        val seen = flip
        onDispose { seen?.close() }
    }
    SystemBars(activity, visible = controls)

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
        snapshotFlow { guides }.first { !it }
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
        val pages = engine ?: return@LaunchedEffect
        val last = end ?: return@LaunchedEffect
        if (reading.isVisit) return@LaunchedEffect
        if (last.progression > ALMOST && pages.isInLastSection() || reading.isOver(pages.chapters, last.totalProgression)) finished = true
    }
    val lifecycle = LocalLifecycleOwner.current
    val waits =
        controls || sheet != null || guides || editing != null || sharing != null || engine?.selected != null || engine?.showsNote == true
    LaunchedEffect(paging, place, waits) {
        val seconds = paging?.takeIf { !waits } ?: return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                delay(seconds * 1_000L)
                engine?.turn(true)
            }
        }
    }
    val playing by catalog.player.playing.collectAsState()
    val turnsByVolume = look.volumeKeys && !waits && speech != Speech.Playing && playing?.plays != true
    DisposableEffect(turnsByVolume) {
        if (turnsByVolume) activity.onVolume = { engine?.turn(it) }
        onDispose { activity.onVolume = null }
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
    val pagingLabel = stringResource(R.string.paging_on, pause(paging ?: 0))
    val stopLabel = stringResource(R.string.stop)
    LaunchedEffect(paging) {
        if (paging == null) return@LaunchedEffect
        val answer = messages.showSnackbar(pagingLabel, stopLabel, duration = SnackbarDuration.Long)
        if (answer == SnackbarResult.ActionPerformed) paging = null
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
    LaunchedEffect(Unit) { if (opened?.device != null && open.at == null) tell(opened, opened.back) }
    LifecycleStartEffect(Unit) {
        reading.resume()
        val check =
            scope.launch {
                val spot = catalog.newer(book.id, known) ?: return@launch
                val left = place
                val pages = snapshotFlow { engine }.filterNotNull().first()
                known = spot
                if (reading.stays(spot.place)) {
                    back = reading.back
                    return@launch
                }
                reading.follow(spot.place)
                pages.goTo(spot.place)
                tell(spot, left)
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
            reading.reached(reached)
            back = reading.back
        }
        val onMiddleTap = {
            engine?.clearFound()
            controls = !controls
        }
        val onMark = { id: String -> editing = id }
        val onFlip = { opens: Boolean ->
            flip = if (opens) flip ?: engine?.let { Flip(it.leaves()) } else null
            if (opens) controls = true
        }
        when (open) {
            is TextBook -> TextPages(open, place, look, onEngine, onPlace, onMiddleTap, { onFlip(true) }, onMark) { jump {} }
            is SheetBook -> SheetPages(open, place, look, onEngine, onPlace, onMiddleTap)
        }
        place?.takeIf { look.footer != Footer.Off && engine?.isFixed() == false }?.let {
            PageFooter(look, it.totalProgression, engine?.chapters.orEmpty(), reading, skipped, Modifier.align(Alignment.BottomCenter))
        }
        val label = @Composable { at: Place ->
            reading.page(at.totalProgression)?.let { stringResource(R.string.page, it) }
                ?: percent(at.totalProgression)
        }
        AnimatedContent(
            flip,
            Modifier.fillMaxSize(),
            transitionSpec = { fadeIn() + scaleIn(initialScale = 1.4f) togetherWith fadeOut() + scaleOut(targetScale = 1.4f) },
        ) { shown ->
            if (shown == null) return@AnimatedContent
            val (top, bottom) = with(LocalDensity.current) { above.toDp() to below.toDp() }
            FlipPreview(
                flip = shown,
                look = look,
                label = label,
                back = { backTo(it, reading) },
                onOpen = { leaf ->
                    if (leaf.key != shown.home?.key) jump { it.goTo(leaf.place) }
                    controls = false
                },
                onBack = { controls = false },
                modifier =
                    Modifier
                        .background(MaterialTheme.colorScheme.surfaceContainerHighest)
                        .pointerInput(Unit) { detectTapGestures { flip = null } }
                        .padding(top = top, bottom = bottom),
            )
        }
        AnimatedVisibility(
            controls,
            Modifier.align(Alignment.TopCenter).onSizeChanged { above = it.height },
            fadeIn(),
            fadeOut(),
        ) {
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
            val mark = { ink: Ink? ->
                engine?.clearSelection()
                catalog.highlight(book.id, selected.whole, selected.over, ink)
            }
            SelectionBar(
                selected = selected,
                entry = entry,
                onInk = { mark(it) },
                onNote = { editing = mark(null) },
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
            AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
                val stop = { paging = null }.takeIf { paging != null }
                val onJump = { progress: Double -> flip?.look(progress) ?: jump { it.goTo(progress) } }
                val measured = Modifier.onSizeChanged { below = it.height }
                BottomControls(
                    open = open,
                    look = look,
                    place = flip?.current?.place ?: place,
                    chapters = engine?.chapters.orEmpty(),
                    marks = marks,
                    reading = reading,
                    skipped = skipped,
                    flip = flip,
                    onFlip = onFlip,
                    onStop = stop,
                    back = back.takeIf { flip == null },
                    onBack = ::goBack,
                    onJump = onJump,
                    modifier = measured,
                ) {
                    if (aloud != null) VoiceBar(catalog, aloud, speech)
                }
            }
        }
        if (guides) {
            TapGuide(look, engine?.isRightToLeft == true) {
                guides = false
                scope.launch(Dispatchers.IO) { library.shelf.guided() }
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
            LookSheet(chosen, open !is SheetBook, onDismiss = { sheet = null }, onChange = catalog::setLook)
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
}

@Composable
private fun SystemBars(
    activity: MainActivity,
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
private fun PageFooter(
    look: Look,
    progress: Double,
    chapters: List<Chapter>,
    reading: Reading,
    skipped: Set<String>,
    modifier: Modifier,
) {
    val outlook = remember(progress, chapters, skipped) { reading.outlook(chapters, progress) }
    val text =
        when (look.footer) {
            Footer.Page -> outlook.page?.let { stringResource(R.string.page_number, it, outlook.pages ?: it) }
            Footer.Chapter -> outlook.chapterMinutes?.let { stringResource(R.string.left_in_chapter, duration(it)) }
            else -> outlook.bookMinutes?.let { stringResource(R.string.left_in_book, duration(it)) }
        }
    Box(
        modifier
            .fillMaxWidth()
            .height(look.bottom(pageEdges()).dp)
            .background(if (look.scroll) Color(look.paper.background) else Color.Transparent),
        Alignment.Center,
    ) {
        Text(
            text ?: percent(progress),
            color = Color(look.paper.ink).copy(alpha = 0.6f),
            fontSize = with(LocalDensity.current) { 12.dp.toSp() },
            maxLines = 1,
        )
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
    flip: Flip?,
    onFlip: (Boolean) -> Unit,
    onStop: (() -> Unit)?,
    back: Place?,
    onBack: (Place) -> Unit,
    onJump: (Double) -> Unit,
    modifier: Modifier,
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
        val at = sliding.takeIf { skims && flip == null }
        val above = Modifier.padding(bottom = 16.dp)
        if (open is SheetBook) SheetPreview(open, look, at, above) else PagePreview(open.book.path, look, at, above)
        var pulled by remember { mutableFloatStateOf(0f) }
        val lift = with(LocalDensity.current) { 32.dp.toPx() }
        val pull =
            Modifier.draggable(
                rememberDraggableState { pulled += it },
                Orientation.Vertical,
                onDragStarted = { pulled = 0f },
                onDragStopped = { if (abs(pulled) > lift) onFlip(pulled < 0) },
            )
        Surface(modifier.fillMaxWidth().then(pull)) {
            Column(Modifier.navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 12.dp)) {
                PullHandle(flip != null) { onFlip(flip == null) }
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
                        flip?.look(it.toDouble(), rests = false)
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
                if (onStop != null) TextButton(onStop) { Text(stringResource(R.string.paging_stop)) }
                if (back != null) {
                    TextButton({ onBack(back) }) { Text(backTo(back, reading)) }
                }
            }
        }
    }
}

@Composable
private fun PullHandle(
    isUp: Boolean,
    onClick: () -> Unit,
) {
    val label = stringResource(if (isUp) R.string.close_previews else R.string.open_previews)
    Box(
        Modifier
            .fillMaxWidth()
            .height(28.dp)
            .clickable(onClick = onClick)
            .semantics { contentDescription = label },
        Alignment.Center,
    ) {
        Box(Modifier.size(36.dp, 4.dp).background(MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f), CircleShape))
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
private fun backTo(
    place: Place,
    reading: Reading,
) = reading.page(place.totalProgression)?.let { stringResource(R.string.back_to_page, it) }
    ?: stringResource(R.string.back_to, percent(place.totalProgression))

@Composable
fun percent(progress: Double) = stringResource(R.string.percent, (progress * 100).roundToInt())

@Composable
private fun duration(minutes: Int) =
    when {
        minutes < 60 -> stringResource(R.string.minutes, minutes)
        minutes % 60 == 0 -> stringResource(R.string.hours, minutes / 60)
        else -> stringResource(R.string.hours_and_minutes, minutes / 60, minutes % 60)
    }

@Composable
private fun pause(seconds: Int) =
    if (seconds < 60) {
        stringResource(R.string.seconds, seconds)
    } else {
        stringResource(R.string.minutes_part, DecimalFormat("#.#").format(seconds / 60.0))
    }

@Composable
private fun TapGuide(
    look: Look,
    isRightToLeft: Boolean,
    onDone: () -> Unit,
) {
    val ink = Color(look.paper.ink)
    val paper = Color(look.paper.background).copy(alpha = 0.95f)
    val sides = listOf(R.string.previous_page, R.string.next_page).let { if (isRightToLeft) it.reversed() else it }
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Column(Modifier.fillMaxSize().background(paper).pointerInput(Unit) { detectTapGestures { onDone() } }) {
            Row(Modifier.weight(1f)) {
                TapZone(sides[0], ink, Modifier.weight(3f).background(ink.copy(alpha = 0.08f)))
                TapZone(R.string.menu, ink, Modifier.weight(4f))
                TapZone(sides[1], ink, Modifier.weight(3f).background(ink.copy(alpha = 0.08f)))
            }
            Column(
                Modifier.fillMaxWidth().navigationBarsPadding().padding(24.dp),
                Arrangement.spacedBy(16.dp),
                Alignment.CenterHorizontally,
            ) {
                Text(stringResource(R.string.guide), color = ink, textAlign = TextAlign.Center)
                Button(onDone) { Text(stringResource(R.string.got_it)) }
            }
        }
    }
}

@Composable
private fun TapZone(
    label: Int,
    ink: Color,
    modifier: Modifier,
) {
    Box(modifier.fillMaxHeight().padding(8.dp), Alignment.Center) {
        Text(stringResource(label), color = ink, textAlign = TextAlign.Center, style = MaterialTheme.typography.titleMedium)
    }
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
                    FilterChip(seconds == paging, { onTurn(seconds) }, { Text(seconds?.let { pause(it) } ?: stringResource(R.string.off)) })
                }
            }
        }
    }
}

fun minuteOfDay() = LocalTime.now().toSecondOfDay() / 60
