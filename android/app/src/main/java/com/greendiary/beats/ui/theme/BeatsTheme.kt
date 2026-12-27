package com.greendiary.beats.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

/**
 * Beats Audiophile Dark Design System — exact color tokens from Beats_for_Android_UI_Design_Kit.html
 */
object BeatsColors {
    val VoidBlack = Color(0xFF000000)      // --void-black
    val Obsidian = Color(0xFF121212)       // --obsidian
    val Charcoal = Color(0xFF181818)       // --charcoal
    val Graphite = Color(0xFF282828)       // --graphite
    val Chalk = Color(0xFFFFFFFF)          // --chalk
    val ChalkSoft = Color(0xFFE6E6E6)      // --chalk-soft
    val Ash = Color(0xFFB3B3B3)            // --ash
    val AshDim = Color(0xFF7A7A7A)         // --ash-dim
    val SignalGreen = Color(0xFF1ED760)    // --signal-green
    val HiResGold = Color(0xFFEBC351)      // --hires-gold
    val HiResGoldBg = Color(0x2EEBC351)    // rgba(235,195,81,0.18)
    val MutedRose = Color(0xFFC47A7A)      // --muted-rose
    val MutedSage = Color(0xFF8AA895)      // --muted-sage
    val Hairline = Color(0x14FFFFFF)       // rgba(255,255,255,0.08)
    val HairlineStrong = Color(0x24FFFFFF) // rgba(255,255,255,0.14)
    val SurfaceBorder = Color(0x12FFFFFF)  // rgba(255,255,255,0.07)
    val PillInactive = Color(0x1AFFFFFF)   // rgba(255,255,255,0.10)
    val TileBg = Color(0x1AFFFFFF)
    val SearchBoxBg = Color(0x7A000000)
    val RowDarkBg = Color(0x52000000)
    val PlayingRowBg = Color(0x1C1ED760)
    val SheetBg = Color(0xFF141414)
    val EqGraphBg = Color(0xFF08080A)
    val ToggleOff = Color(0xFF333333)
}

private val BeatsDarkScheme = darkColorScheme(
    primary = BeatsColors.SignalGreen,
    onPrimary = BeatsColors.VoidBlack,
    secondary = BeatsColors.Chalk,
    onSecondary = BeatsColors.VoidBlack,
    tertiary = BeatsColors.HiResGold,
    background = BeatsColors.VoidBlack,
    onBackground = BeatsColors.Chalk,
    surface = BeatsColors.Obsidian,
    onSurface = BeatsColors.Chalk,
    surfaceVariant = BeatsColors.Charcoal,
    onSurfaceVariant = BeatsColors.Ash,
    outline = BeatsColors.Hairline,
    outlineVariant = BeatsColors.HairlineStrong,
    error = BeatsColors.MutedRose,
)

private val BeatsTypography = Typography(
    headlineMedium = TextStyle(fontSize = 26.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.6).sp),
    headlineSmall = TextStyle(fontSize = 24.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.4).sp),
    titleLarge = TextStyle(fontSize = 20.sp, fontWeight = FontWeight.Bold),
    titleMedium = TextStyle(fontSize = 17.sp, fontWeight = FontWeight.SemiBold),
    titleSmall = TextStyle(fontSize = 15.sp, fontWeight = FontWeight.SemiBold),
    bodyLarge = TextStyle(fontSize = 16.sp, fontWeight = FontWeight.Normal),
    bodyMedium = TextStyle(fontSize = 14.5.sp, fontWeight = FontWeight.Normal),
    bodySmall = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.Normal),
    labelLarge = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.SemiBold),
    labelMedium = TextStyle(fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold),
    labelSmall = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.Bold),
)

@Composable
fun BeatsTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = BeatsDarkScheme,
        typography = BeatsTypography,
        content = content,
    )
}
