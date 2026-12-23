package app.oneconnect.android

import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

// Colours come from packages/design-tokens via the generated Tokens object.
// Every Material role is set: one left out falls back to Material's purple.
// The interface is black, white and greys; only a status has a colour. Material picks
// text by looking up its background's role, so no two roles with different text share one.
private val DarkColors = darkColorScheme(
    primary = Tokens.Dark.accent, onPrimary = Tokens.Dark.onAccent, primaryContainer = Tokens.Dark.accentDim, onPrimaryContainer = Tokens.Dark.accent, inversePrimary = Tokens.Light.accent,
    secondary = Tokens.Dark.accent, onSecondary = Tokens.Dark.onAccent, secondaryContainer = Tokens.Dark.accentDim, onSecondaryContainer = Tokens.Dark.accent,
    tertiary = Tokens.Dark.muted, onTertiary = Tokens.Dark.bg, tertiaryContainer = Tokens.Dark.warningDim, onTertiaryContainer = Tokens.Dark.text,
    background = Tokens.Dark.bg, onBackground = Tokens.Dark.text, surface = Tokens.Dark.surface, onSurface = Tokens.Dark.text,
    surfaceVariant = Tokens.Dark.surfaceHover, onSurfaceVariant = Tokens.Dark.muted, surfaceTint = Tokens.Dark.surface, inverseSurface = Tokens.Dark.text, inverseOnSurface = Tokens.Dark.bg,
    error = Tokens.Dark.danger, onError = Tokens.Dark.bg, errorContainer = Tokens.Dark.warningDim, onErrorContainer = Tokens.Dark.text,
    // Control borders (switches, inputs) need 3:1 against their surface; dividers use outlineVariant.
    outline = Tokens.Dark.controlBorder, outlineVariant = Tokens.Dark.border, scrim = Tokens.Dark.scrim,
    surfaceBright = Tokens.Dark.surfaceHover, surfaceDim = Tokens.Dark.bg, surfaceContainerLowest = Tokens.Dark.bg, surfaceContainerLow = Tokens.Dark.surfaceHigh,
    surfaceContainer = Tokens.Dark.sidebar, surfaceContainerHigh = Tokens.Dark.surfaceHigh, surfaceContainerHighest = Tokens.Dark.surfaceHover,
)
private val LightColors = lightColorScheme(
    primary = Tokens.Light.accent, onPrimary = Tokens.Light.onAccent, primaryContainer = Tokens.Light.accentDim, onPrimaryContainer = Tokens.Light.accent, inversePrimary = Tokens.Dark.accent,
    secondary = Tokens.Light.accent, onSecondary = Tokens.Light.onAccent, secondaryContainer = Tokens.Light.accentDim, onSecondaryContainer = Tokens.Light.accent,
    tertiary = Tokens.Light.muted, onTertiary = Tokens.Light.surface, tertiaryContainer = Tokens.Light.warningDim, onTertiaryContainer = Tokens.Light.text,
    background = Tokens.Light.bg, onBackground = Tokens.Light.text, surface = Tokens.Light.surface, onSurface = Tokens.Light.text,
    surfaceVariant = Tokens.Light.surfaceHover, onSurfaceVariant = Tokens.Light.muted, surfaceTint = Tokens.Light.surface, inverseSurface = Tokens.Light.text, inverseOnSurface = Tokens.Light.bg,
    error = Tokens.Light.danger, onError = Tokens.Light.onAccent, errorContainer = Tokens.Light.warningDim, onErrorContainer = Tokens.Light.text,
    outline = Tokens.Light.controlBorder, outlineVariant = Tokens.Light.border, scrim = Tokens.Light.scrim,
    surfaceBright = Tokens.Light.surface, surfaceDim = Tokens.Light.surfaceHover, surfaceContainerLowest = Tokens.Light.surface, surfaceContainerLow = Tokens.Light.surfaceHigh,
    surfaceContainer = Tokens.Light.sidebar, surfaceContainerHigh = Tokens.Light.surfaceHigh, surfaceContainerHighest = Tokens.Light.surfaceHover,
)

enum class ThemeChoice {
    SYSTEM, LIGHT, DARK;
    fun isDark(system: Boolean) = when (this) { SYSTEM -> system; LIGHT -> false; DARK -> true }
    /** Dark unless someone chooses otherwise. */
    companion object { fun from(value: String?) = entries.firstOrNull { it.name.equals(value, ignoreCase = true) } ?: DARK }
}

/** Connected. The one place the interface is green. */
internal val LocalOnline = staticCompositionLocalOf { Tokens.Dark.online }
/** The chosen part of a segmented control. */
internal val LocalSelected = staticCompositionLocalOf { Tokens.Dark.selected }
/** The app's own Animations setting; Android's "Remove animations" applies on top of it. */
internal val LocalMotion = staticCompositionLocalOf { true }

/** Geist, as on the desktop. Scripts it doesn't cover use the phone's own font. */
@OptIn(ExperimentalTextApi::class)
private fun geist(weight: Int) = Font(R.font.geist, FontWeight(weight), variationSettings = FontVariation.Settings(FontVariation.weight(weight)))
internal val Geist = FontFamily(geist(400), geist(500), geist(600), geist(700))

private fun style(weight: Int, size: Int, line: Int, spacing: Double = 0.0) =
    TextStyle(fontFamily = Geist, fontWeight = FontWeight(weight), fontSize = size.sp, lineHeight = line.sp, letterSpacing = spacing.sp)

/** 12 sp is the smallest label. */
private val Type = Typography(
    displayLarge = style(600, 44, 50, -1.4), displayMedium = style(600, 36, 42, -1.1), displaySmall = style(600, 30, 36, -.9),
    headlineLarge = style(600, 28, 34, -.7), headlineMedium = style(600, 24, 30, -.5), headlineSmall = style(600, 21, 27, -.4),
    titleLarge = style(600, 18, 24, -.2), titleMedium = style(600, 16, 22, -.1), titleSmall = style(500, 14, 19),
    bodyLarge = style(400, 16, 23), bodyMedium = style(400, 14, 20), bodySmall = style(400, 12, 17),
    labelLarge = style(500, 15, 20), labelMedium = style(500, 12, 16), labelSmall = style(500, 12, 16),
)

@Composable fun OneConnectTheme(dark: Boolean = true, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalOnline provides if (dark) Tokens.Dark.online else Tokens.Light.online, LocalSelected provides if (dark) Tokens.Dark.selected else Tokens.Light.selected) {
        MaterialTheme(colorScheme = if (dark) DarkColors else LightColors, typography = Type, content = content)
    }
}
