package app.shelfmark.android

import android.app.TimePickerDialog
import android.content.Context
import android.text.format.DateFormat
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SheetValue
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.shelfmark.epub.EpubReader
import app.shelfmark.epub.ReaderException
import app.shelfmark.epub.Screen
import app.shelfmark.library.Catalog
import app.shelfmark.reader.Align
import app.shelfmark.reader.Footer
import app.shelfmark.reader.Lines
import app.shelfmark.reader.Look
import app.shelfmark.reader.Margins
import app.shelfmark.reader.Night
import app.shelfmark.reader.Paper
import app.shelfmark.reader.Paragraphs
import app.shelfmark.reader.Spacing
import app.shelfmark.reader.Typeface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import kotlin.math.roundToInt

private const val PREVIEW = "preview.epub"

@Composable
fun ReaderSettingsScreen(
    catalog: Catalog,
    onBack: () -> Unit,
) {
    val settings by catalog.reader.collectAsState()
    val look = settings.look
    SettingsPage(stringResource(R.string.reader), remember { SnackbarHostState() }, onBack) {
        item { LookPreview(look.shown(LocalDark.current, minuteOfDay())) }
        item { Block { PaperSettings(look, catalog::setLook) } }
        item { Block { TextSettings(look, catalog::setLook) } }
        item { Block { SpacingSettings(look, catalog::setLook) } }
        item { Block { TurnSettings(look, true, catalog::setLook) } }
        item { Block { FooterSettings(look, catalog::setLook) } }
        item {
            Block {
                Setting(stringResource(R.string.share_look), stringResource(R.string.share_look_hint), settings.shared, catalog::shareLook)
                if (!settings.isStandard) {
                    TextButton(catalog::resetLook, contentPadding = PaddingValues()) { Text(stringResource(R.string.reset_look)) }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LookSheet(
    look: Look,
    flows: Boolean,
    onDismiss: () -> Unit,
    onChange: (Look) -> Unit,
) {
    ModalBottomSheet(onDismiss, sheetState = rememberBottomSheetState(SheetValue.Hidden, FULL)) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 24.dp),
            Arrangement.spacedBy(16.dp),
        ) {
            PaperSettings(look, onChange)
            if (flows) TextSettings(look, onChange)
            if (flows) SpacingSettings(look, onChange)
            TurnSettings(look, flows, onChange)
            if (flows) FooterSettings(look, onChange)
        }
    }
}

@Composable
private fun LookPreview(look: Look) {
    val context = LocalContext.current
    val shape = RoundedCornerShape(16.dp)
    BoxWithConstraints(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .height(200.dp)
            .clip(shape)
            .background(Color(look.paper.background))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
    ) {
        val screen = Screen(constraints.maxWidth.toUInt(), constraints.maxHeight.toUInt(), LocalDensity.current.density)
        val style = look.copy(footer = Footer.Off).toStyle().copy(scroll = false)
        val picture by produceState<ImageBitmap?>(null, screen, style) {
            value =
                withContext(Dispatchers.IO) {
                    try {
                        EpubReader.open(context.preview(), screen, style).use { it.picture(0.0, screen.width.toInt()) }
                    } catch (_: ReaderException) {
                        null
                    }
                }
        }
        picture?.let { Image(it, null, Modifier.fillMaxSize()) }
    }
}

private fun Context.preview(): String {
    val file = File(cacheDir, PREVIEW)
    val next = File.createTempFile("preview", null, cacheDir)
    assets.open(PREVIEW).use { from -> next.outputStream().use { from.copyTo(it) } }
    next.renameTo(file)
    return file.path
}

@Composable
private fun PaperSettings(
    look: Look,
    onChange: (Look) -> Unit,
) = Column {
    Heading(stringResource(R.string.paper))
    Row(Modifier.fillMaxWidth().padding(top = 8.dp).selectableGroup()) {
        Paper.entries.forEach { paper ->
            PaperCard(paper, paper == look.paper, Modifier.weight(1f)) { onChange(look.copy(paper = paper)) }
        }
    }
    if (look.paper != Paper.Phone) return@Column
    Setting(R.string.night) {
        Choice(listOf(false, true), look.night != null, { stringResource(if (it) R.string.set_times else R.string.phone) }) {
            onChange(look.during(if (it) Night() else null))
        }
    }
    look.night?.let { night ->
        Row(Modifier.fillMaxWidth(), Arrangement.End) {
            TimeButton(R.string.from, night.from) { onChange(look.during(night.copy(from = it))) }
            TimeButton(R.string.to, night.to) { onChange(look.during(night.copy(to = it))) }
        }
    }
}

@Composable
private fun PaperCard(
    paper: Paper,
    chosen: Boolean,
    modifier: Modifier,
    onChoose: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val half = Paper.Dark.takeIf { paper == Paper.Phone } ?: paper
    val fill = Brush.horizontalGradient(0.5f to Color(paper.background), 0.5f to Color(half.background))
    Column(
        modifier.clip(RoundedCornerShape(12.dp)).selectable(chosen, role = Role.RadioButton, onClick = onChoose).padding(vertical = 8.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier
                .size(44.dp)
                .background(fill, CircleShape)
                .border(if (chosen) 3.dp else 1.dp, if (chosen) colors.primary else colors.outline, CircleShape),
            Alignment.Center,
        ) {
            if (half == paper) Text("Aa", Modifier.clearAndSetSemantics {}, color = Color(paper.ink))
        }
        Text(stringResource(paper.label), maxLines = 1, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
private fun TextSettings(
    look: Look,
    onChange: (Look) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Heading(stringResource(R.string.text))
    Setting(R.string.text_size) {
        val smaller = stringResource(R.string.smaller)
        val larger = stringResource(R.string.larger)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            OutlinedButton({ onChange(look.smaller()) }, Modifier.semantics { contentDescription = smaller }) { Text("−") }
            Text(stringResource(R.string.percent, (look.size * 100).roundToInt()))
            OutlinedButton({ onChange(look.larger()) }, Modifier.semantics { contentDescription = larger }) { Text("+") }
        }
    }
    Setting(R.string.font) {
        Choice(Typeface.entries, look.font, { stringResource(it.label) }) { onChange(look.copy(font = it)) }
    }
    Setting(R.string.align) {
        Choice(Align.entries, look.align, { stringResource(it.label) }) { onChange(look.copy(align = it)) }
    }
    Setting(stringResource(R.string.hyphenate), null, look.hyphenate) { onChange(look.copy(hyphenate = it)) }
}

@Composable
private fun SpacingSettings(
    look: Look,
    onChange: (Look) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Heading(stringResource(R.string.spacing))
    Setting(R.string.lines) {
        Choice(Lines.entries, look.lines, { it.height?.toString() ?: stringResource(R.string.as_book) }) { onChange(look.copy(lines = it)) }
    }
    Setting(R.string.paragraphs) {
        Choice(Paragraphs.entries, look.paragraphs, { stringResource(it.label) }) { onChange(look.copy(paragraphs = it)) }
    }
    Setting(R.string.letters) {
        Choice(Spacing.entries, look.letters, { stringResource(it.label) }) { onChange(look.copy(letters = it)) }
    }
    Setting(R.string.between_words) {
        Choice(Spacing.entries, look.words, { stringResource(it.label) }) { onChange(look.copy(words = it)) }
    }
    Setting(R.string.margins) {
        Choice(Margins.entries, look.margins, { stringResource(it.label) }) { onChange(look.copy(margins = it)) }
    }
}

@Composable
private fun TurnSettings(
    look: Look,
    flows: Boolean,
    onChange: (Look) -> Unit,
) = Column {
    Heading(stringResource(R.string.turning))
    if (flows) Setting(stringResource(R.string.scroll), null, look.scroll) { onChange(look.copy(scroll = it)) }
    Setting(stringResource(R.string.slide), null, look.slide) { onChange(look.copy(slide = it)) }
    Setting(stringResource(R.string.edges_forward), null, look.edgesForward) { onChange(look.copy(edgesForward = it)) }
    Setting(stringResource(R.string.volume_keys), stringResource(R.string.volume_keys_hint), look.volumeKeys) {
        onChange(look.copy(volumeKeys = it))
    }
}

@Composable
private fun FooterSettings(
    look: Look,
    onChange: (Look) -> Unit,
) = Column(Modifier.selectableGroup()) {
    Heading(stringResource(R.string.footer))
    Footer.entries.forEach { footer ->
        Choice(stringResource(footer.label), footer == look.footer) { onChange(look.copy(footer = footer)) }
    }
}

@Composable
private fun Setting(
    label: Int,
    control: @Composable () -> Unit,
) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Text(stringResource(label))
        Box(Modifier.weight(1f), Alignment.CenterEnd) { control() }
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

private val Paragraphs.label
    get() =
        when (this) {
            Paragraphs.Book -> R.string.as_book
            Paragraphs.Joined -> R.string.joined
            Paragraphs.Small -> R.string.small
            Paragraphs.Large -> R.string.large
        }

private val Spacing.label
    get() =
        when (this) {
            Spacing.Normal -> R.string.normal
            Spacing.Wide -> R.string.wide
            Spacing.Wider -> R.string.wider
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
            Paper.Black -> R.string.black
        }

private val Footer.label
    get() =
        when (this) {
            Footer.Off -> R.string.footer_off
            Footer.Page -> R.string.footer_page
            Footer.Chapter -> R.string.footer_chapter
            Footer.Book -> R.string.footer_book
        }
