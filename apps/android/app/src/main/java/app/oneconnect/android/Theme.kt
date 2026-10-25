package app.oneconnect.android

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

val Mint = Color(0xFF5FE0CD)
val Lime = Color(0xFFCEF780)
private val DarkColors = darkColorScheme(
    secondaryContainer = Color(0xFF193B37), onSecondaryContainer = Mint,
    primary = Mint, onPrimary = Color(0xFF08241F), secondary = Lime, onSecondary = Color(0xFF23300F),
    background = Color(0xFF101416), onBackground = Color(0xFFF4F7F5), surface = Color(0xFF1C2325), onSurface = Color(0xFFF4F7F5),
    surfaceVariant = Color(0xFF293235), onSurfaceVariant = Color(0xFFABBAB6), outline = Color(0xFF374440), error = Color(0xFFFFB4A9),
)
private val LightColors = lightColorScheme(
    secondaryContainer = Color(0xFFD9F3E9), onSecondaryContainer = Color(0xFF007F70),
    primary = Color(0xFF007F70), onPrimary = Color.White, secondary = Color(0xFF4E681E), onSecondary = Color.White,
    background = Color(0xFFF3F6F3), onBackground = Color(0xFF101916), surface = Color.White, onSurface = Color(0xFF101916),
    surfaceVariant = Color(0xFFE7EEE8), onSurfaceVariant = Color(0xFF53645C), outline = Color(0xFFCFDAD1),
)

@Composable fun OneConnectTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = if (dark) DarkColors else LightColors,
        typography = Typography(
            displaySmall = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Bold, fontSize = 42.sp, lineHeight = 45.sp, letterSpacing = (-1.8).sp),
            headlineMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Bold, fontSize = 30.sp, letterSpacing = (-0.7).sp),
            titleLarge = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 21.sp),
            titleMedium = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 17.sp),
            bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 23.sp),
            bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 21.sp),
            labelLarge = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 14.sp),
        ),
        content = content,
    )
}
