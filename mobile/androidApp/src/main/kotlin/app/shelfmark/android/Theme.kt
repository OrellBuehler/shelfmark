package app.shelfmark.android

import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import app.shelfmark.library.Appearance
import app.shelfmark.library.Brightness

val LocalDark = staticCompositionLocalOf { false }

@Composable
fun ComponentActivity.ShelfmarkTheme(
    appearance: Appearance,
    content: @Composable () -> Unit,
) {
    val dark =
        when (appearance.brightness) {
            Brightness.Phone -> isSystemInDarkTheme()
            Brightness.Light -> false
            Brightness.Dark -> true
        }
    LaunchedEffect(dark) {
        val bars = SystemBarStyle.auto(Color.Transparent.toArgb(), Color.Transparent.toArgb()) { dark }
        enableEdgeToEdge(bars, bars)
    }
    val theme = appearance.theme
    val palette = if (dark) theme.dark else theme.light
    val base = if (dark) darkColorScheme() else lightColorScheme()
    MaterialTheme(
        colorScheme =
            base.copy(
                primary = Color(palette.accent),
                onPrimary = Color(palette.onAccent),
                secondary = Color(palette.accent),
                secondaryContainer = Color(palette.soft),
                onSecondaryContainer = Color(palette.softInk),
                background = Color(palette.background),
                onBackground = Color(palette.ink),
                surface = Color(palette.surface),
                onSurface = Color(palette.ink),
                onSurfaceVariant = Color(palette.muted),
                surfaceContainerLow = Color(palette.surface),
                surfaceContainer = Color(palette.surface),
                surfaceContainerHigh = Color(palette.surface),
                surfaceContainerHighest = Color(if (palette.line == palette.ink) palette.soft else palette.line),
                inverseSurface = Color(palette.ink),
                inverseOnSurface = Color(palette.background),
                inversePrimary = Color((if (dark) theme.light else theme.dark).accent),
                outline = Color(palette.muted),
                outlineVariant = Color(palette.line),
            ),
    ) {
        CompositionLocalProvider(LocalDark provides dark, content)
    }
}
