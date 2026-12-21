package dev.materiallinux.app.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp

/**
 * Material You theme.
 *
 * On Android 12+ the palette comes from the user's wallpaper through the
 * system dynamic color schemes. Older devices use a green fallback palette.
 */
@Composable
fun MaterialLinuxTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val colorScheme = when {
        dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (darkTheme) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)

        darkTheme -> darkColorScheme(
            primary = Color(0xFF8FD9B6),
            onPrimary = Color(0xFF00382A),
            primaryContainer = Color(0xFF1B5240),
            onPrimaryContainer = Color(0xFFB7F0D2),
            secondary = Color(0xFFB4CCC0),
            onSecondary = Color(0xFF20352B),
            secondaryContainer = Color(0xFF364B41),
            onSecondaryContainer = Color(0xFFD0E8DC),
            tertiary = Color(0xFFA9CBE3),
            onTertiary = Color(0xFF0B3448),
            background = Color(0xFF0E1512),
            onBackground = Color(0xFFDDE5E0),
            surface = Color(0xFF0E1512),
            onSurface = Color(0xFFDDE5E0),
            surfaceVariant = Color(0xFF3F4944),
            onSurfaceVariant = Color(0xFFBEC9C3),
            outline = Color(0xFF89938E),
        )

        else -> lightColorScheme(
            primary = Color(0xFF146C50),
            onPrimary = Color.White,
            primaryContainer = Color(0xFFA2F2CE),
            onPrimaryContainer = Color(0xFF002116),
            secondary = Color(0xFF4D6358),
            onSecondary = Color.White,
            secondaryContainer = Color(0xFFD0E8DB),
            onSecondaryContainer = Color(0xFF0A1F16),
            tertiary = Color(0xFF3F6375),
            onTertiary = Color.White,
            background = Color(0xFFF6FBF6),
            onBackground = Color(0xFF171D1A),
            surface = Color(0xFFF6FBF6),
            onSurface = Color(0xFF171D1A),
            surfaceVariant = Color(0xFFDCE5DF),
            onSurfaceVariant = Color(0xFF404944),
            outline = Color(0xFF707974),
        )
    }

    MaterialTheme(
        colorScheme = colorScheme,
        shapes = Shapes(
            extraSmall = RoundedCornerShape(8.dp),
            small = RoundedCornerShape(12.dp),
            medium = RoundedCornerShape(18.dp),
            large = RoundedCornerShape(24.dp),
            extraLarge = RoundedCornerShape(30.dp),
        ),
        content = content,
    )
}
