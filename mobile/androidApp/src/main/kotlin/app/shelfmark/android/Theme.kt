package app.shelfmark.android

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import app.shelfmark.reader.Palette

@Composable
fun ShelfmarkTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val palette = if (dark) Palette.Dark else Palette.Light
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
                surfaceContainerHighest = Color(palette.line),
                inverseSurface = Color(palette.ink),
                inverseOnSurface = Color(palette.background),
                inversePrimary = Color((if (dark) Palette.Light else Palette.Dark).accent),
                outline = Color(palette.muted),
                outlineVariant = Color(palette.line),
            ),
        content = content,
    )
}
