package app.businessos.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Design tokens from SPEC section 6.2. */
private val Light = lightColorScheme(
    primary = Color(0xFF0B6E4F),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD6EDE3),
    onPrimaryContainer = Color(0xFF06402E),
    secondary = Color(0xFF0B6E4F),
    secondaryContainer = Color(0xFFDDEBE4),
    onSecondaryContainer = Color(0xFF14201B),
    background = Color(0xFFF6F7F4),
    onBackground = Color(0xFF14201B),
    surface = Color(0xFFF6F7F4),
    onSurface = Color(0xFF14201B),
    surfaceVariant = Color(0xFFE6EBE7),
    onSurfaceVariant = Color(0xFF5B6660),
    surfaceContainerLowest = Color.White,
    surfaceContainerLow = Color.White,
    surfaceContainer = Color.White,
    surfaceContainerHigh = Color.White,
    surfaceContainerHighest = Color(0xFFE9EEEA),
    outline = Color(0xFF75807A),
    outlineVariant = Color(0xFFCDD4CF),
    error = Color(0xFFB3261E),
    errorContainer = Color(0xFFF9DEDC),
    onErrorContainer = Color(0xFF601410),
)

private val Dark = darkColorScheme(
    primary = Color(0xFF5FD3A6),
    onPrimary = Color(0xFF00382A),
    primaryContainer = Color(0xFF0F4635),
    onPrimaryContainer = Color(0xFFC4F0DD),
    secondary = Color(0xFF5FD3A6),
    secondaryContainer = Color(0xFF24352E),
    onSecondaryContainer = Color(0xFFE6ECE8),
    background = Color(0xFF0E1512),
    onBackground = Color(0xFFE6ECE8),
    surface = Color(0xFF0E1512),
    onSurface = Color(0xFFE6ECE8),
    surfaceVariant = Color(0xFF24302A),
    onSurfaceVariant = Color(0xFFA3B0A9),
    surfaceContainerLowest = Color(0xFF18211D),
    surfaceContainerLow = Color(0xFF18211D),
    surfaceContainer = Color(0xFF18211D),
    surfaceContainerHigh = Color(0xFF1E2924),
    surfaceContainerHighest = Color(0xFF24302A),
    outline = Color(0xFF87938D),
    outlineVariant = Color(0xFF36443D),
    error = Color(0xFFF2B8B5),
    onError = Color(0xFF601410),
    errorContainer = Color(0xFF5C1A16),
    onErrorContainer = Color(0xFFF9DEDC),
)

/** Warning text colour: at least 4.5:1 on the card surface of each theme. */
val LocalWarning = staticCompositionLocalOf { Color.Unspecified }

/** Hindi needs taller lines; tabular figures keep money columns straight. */
private fun style(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) = TextStyle(
    fontSize = size.sp, lineHeight = line.sp, fontWeight = weight, fontFeatureSettings = "tnum",
)

private val Type = Typography(
    headlineMedium = style(28, 38, FontWeight.SemiBold),
    headlineSmall = style(28, 38, FontWeight.SemiBold),
    titleLarge = style(20, 30, FontWeight.SemiBold),
    titleMedium = style(16, 26, FontWeight.SemiBold),
    titleSmall = style(14, 22, FontWeight.SemiBold),
    bodyLarge = style(16, 26),
    bodyMedium = style(14, 22),
    bodySmall = style(14, 20),
    labelLarge = style(14, 22, FontWeight.SemiBold),
    labelMedium = style(12, 18, FontWeight.Medium),
    labelSmall = style(12, 18, FontWeight.Medium),
)

private val Corners = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(16.dp),
    large = RoundedCornerShape(16.dp),
    extraLarge = RoundedCornerShape(24.dp),
)

@Composable
fun BusinessTheme(choice: String, content: @Composable () -> Unit) {
    val dark = when (choice) {
        "dark" -> true
        "light" -> false
        else -> isSystemInDarkTheme()
    }
    MaterialTheme(if (dark) Dark else Light, shapes = Corners, typography = Type) {
        androidx.compose.runtime.CompositionLocalProvider(
            LocalWarning provides if (dark) Color(0xFFFFC077) else Color(0xFF8A5300),
            content = content,
        )
    }
}
