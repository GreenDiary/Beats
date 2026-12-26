package com.greendiary.beats.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

object BeatsColors {
    val Canvas = Color(0xFF000000)
    val Surface = Color(0xFF121212)
    val Card = Color(0xFF181818)
    val CardHover = Color(0xFF222222)
    val Hairline = Color(0xFF282828)
    val Green = Color(0xFF1ED760)
    val HiResGold = Color(0xFFEAB308)
    val TextPrimary = Color(0xFFFFFFFF)
    val TextSecondary = Color(0xFFB3B3B3)
    val TextTertiary = Color(0xFF6E6E6E)
    val SageConfirm = Color(0xFF7FA88C)
    val RoseCancel = Color(0xFFC87880)
}

private val BeatsDarkScheme = darkColorScheme(
    primary = BeatsColors.Green,
    onPrimary = Color.Black,
    secondary = BeatsColors.TextPrimary,
    onSecondary = Color.Black,
    background = BeatsColors.Canvas,
    onBackground = BeatsColors.TextPrimary,
    surface = BeatsColors.Surface,
    onSurface = BeatsColors.TextPrimary,
    surfaceVariant = BeatsColors.Card,
    onSurfaceVariant = BeatsColors.TextSecondary,
    outline = BeatsColors.Hairline,
    error = BeatsColors.RoseCancel,
)

@Composable
fun BeatsTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = BeatsDarkScheme,
        content = content,
    )
}
