package app.shelfmark.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Brightness
import app.shelfmark.library.Catalog
import app.shelfmark.reader.Palette
import app.shelfmark.reader.Theme

@Composable
fun AppearanceScreen(
    catalog: Catalog,
    onBack: () -> Unit,
) {
    val now by catalog.appearance.collectAsState()
    SettingsPage(stringResource(R.string.appearance), remember { SnackbarHostState() }, onBack) {
        item {
            Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().selectableGroup(), Arrangement.spacedBy(12.dp)) {
                Heading(stringResource(R.string.theme))
                Theme.entries.chunked(2).forEach { pair ->
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        pair.forEach { theme ->
                            ThemeCard(theme, theme == now.theme, Modifier.weight(1f)) { catalog.setAppearance(now.copy(theme = theme)) }
                        }
                    }
                }
            }
        }
        item {
            Block {
                Heading(stringResource(R.string.brightness))
                Column(Modifier.selectableGroup()) {
                    Brightness.entries.forEach { brightness ->
                        Choice(brightness.label, brightness == now.brightness) { catalog.setAppearance(now.copy(brightness = brightness)) }
                    }
                }
            }
        }
        item {
            Block {
                Setting(stringResource(R.string.share_theme), stringResource(R.string.share_theme_hint), now.shared) {
                    catalog.setAppearance(now.copy(shared = it))
                }
            }
        }
    }
}

@Composable
private fun ThemeCard(
    theme: Theme,
    chosen: Boolean,
    modifier: Modifier,
    onChoose: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier
            .clip(shape)
            .background(colors.surface)
            .border(if (chosen) 2.dp else 1.dp, if (chosen) colors.primary else colors.outlineVariant, shape)
            .selectable(chosen, role = Role.RadioButton, onClick = onChoose),
    ) {
        Preview(if (LocalDark.current) theme.dark else theme.light)
        Column(Modifier.padding(12.dp, 8.dp, 12.dp, 12.dp)) {
            Text(theme.label, fontWeight = FontWeight.SemiBold)
            Muted(theme.hint)
        }
    }
}

@Composable
private fun Preview(palette: Palette) {
    val bar = @Composable { color: Long, width: Int -> Box(Modifier.size(width.dp, 6.dp).background(Color(color), CircleShape)) }
    Row(
        Modifier
            .fillMaxWidth()
            .height(76.dp)
            .background(Color(palette.background))
            .padding(14.dp, 14.dp, 14.dp, 0.dp),
        Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.width(34.dp).height(51.dp).background(Color(palette.accent), RoundedCornerShape(5.dp)))
        Column(
            Modifier
                .weight(1f)
                .height(62.dp)
                .background(Color(palette.surface), RoundedCornerShape(topStart = 8.dp, topEnd = 8.dp))
                .padding(10.dp),
            Arrangement.spacedBy(7.dp),
            Alignment.Start,
        ) {
            bar(palette.ink, 52)
            bar(palette.muted, 36)
            Box(Modifier.size(32.dp, 12.dp).background(Color(palette.soft), CircleShape))
        }
    }
}
