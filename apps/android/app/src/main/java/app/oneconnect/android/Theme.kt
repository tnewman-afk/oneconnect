package app.oneconnect.android

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

// Colours come from packages/design-tokens via the generated Tokens object.
val Mint = Tokens.Dark.accent
val Lime = Tokens.Dark.lime
private val DarkColors = darkColorScheme(
    secondaryContainer = Tokens.Dark.accentDim, onSecondaryContainer = Tokens.Dark.accent,
    primary = Tokens.Dark.accent, onPrimary = Tokens.Dark.onAccent, secondary = Tokens.Dark.lime, onSecondary = Tokens.Dark.onAccent,
    background = Tokens.Dark.bg, onBackground = Tokens.Dark.text, surface = Tokens.Dark.surface, onSurface = Tokens.Dark.text,
    surfaceVariant = Tokens.Dark.surfaceHover, onSurfaceVariant = Tokens.Dark.muted, error = Tokens.Dark.danger,
    // Control borders (switches, inputs) need 3:1 against their surface; dividers use outlineVariant.
    outline = Tokens.Dark.controlBorder, outlineVariant = Tokens.Dark.border,
)
private val LightColors = lightColorScheme(
    secondaryContainer = Tokens.Light.accentDim, onSecondaryContainer = Tokens.Light.accent,
    primary = Tokens.Light.accent, onPrimary = Tokens.Light.onAccent, secondary = Tokens.Light.lime, onSecondary = Tokens.Light.onAccent,
    background = Tokens.Light.bg, onBackground = Tokens.Light.text, surface = Tokens.Light.surface, onSurface = Tokens.Light.text,
    surfaceVariant = Tokens.Light.surfaceHover, onSurfaceVariant = Tokens.Light.muted, error = Tokens.Light.danger,
    outline = Tokens.Light.controlBorder, outlineVariant = Tokens.Light.border,
)

enum class ThemeChoice {
    SYSTEM, LIGHT, DARK;
    fun isDark(system: Boolean) = when (this) { SYSTEM -> system; LIGHT -> false; DARK -> true }
    companion object { fun from(value: String?) = entries.firstOrNull { it.name.equals(value, ignoreCase = true) } ?: SYSTEM }
}

/** The Material 3 type scale; 12 sp is the smallest label. */
@Composable fun OneConnectTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = if (dark) DarkColors else LightColors,
        typography = Typography(
            headlineMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Bold, fontSize = 28.sp, lineHeight = 34.sp),
            titleLarge = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 22.sp, lineHeight = 28.sp),
            titleMedium = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 17.sp, lineHeight = 24.sp),
            bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 23.sp),
            bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 20.sp),
            labelLarge = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 14.sp),
        ),
        content = content,
    )
}
