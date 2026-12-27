package com.greendiary.beats.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

object BeatsColors {
    val VoidBlack = Color(0xFF000000)
    val Canvas = VoidBlack
    val Obsidian = Color(0xFF121212)
    val Surface = Obsidian
    val ObsidianElevated = Color(0xFF181818)
    val Card = ObsidianElevated
    val Graphite = Color(0xFF1E1E1E)
    val GraphiteHover = Color(0xFF282828)
    val SheetBg = Color(0xFF141416)
    val EqGraphBg = Color(0xFF08080A)
    val NowPlayingBase = Color(0xFF0A0A0A)

    val Hairline = Color(0x14FFFFFF)        // rgba(255,255,255,0.08)
    val HairlineStrong = Color(0x24FFFFFF)  // rgba(255,255,255,0.14)
    val SurfaceBorder = Color(0x0DFFFFFF)   // rgba(255,255,255,0.05)

    val Chalk = Color(0xFFFFFFFF)
    val TextPrimary = Chalk
    val ChalkSoft = Color(0xFFE6E6E6)
    val Ash = Color(0xFF9A9A9A)
    val TextSecondary = Ash
    val AshDim = Color(0xFF6B6B6B)
    val TextTertiary = AshDim

    val SignalGreen = Color(0xFF1ED760)
    val Green = SignalGreen
    val SignalGreenSoft = Color(0x241ED760) // rgba(30,215,96,0.14)
    val PlayingRowBg = Color(0x1A1ED760)    // rgba(30,215,96,0.10)

    val MutedSage = Color(0xFF8AC49E)
    val SageConfirm = MutedSage
    val MutedRose = Color(0xFFC88A8A)
    val RoseCancel = MutedRose

    val HiResGold = Color(0xFFE2C675)
    val HiResGoldBg = Color(0x1FE2C675)

    val PillInactive = Color(0x1AFFFFFF)    // rgba(255,255,255,0.10)
    val TileBg = Color(0x14FFFFFF)          // rgba(255,255,255,0.08)
    val RowDarkBg = Color(0x57000000)       // rgba(0,0,0,0.34)
    val SearchBoxBg = Color(0x6B000000)     // rgba(0,0,0,0.42)
    val ToggleOff = Color(0xFF2C2C2E)
    val DefaultAmbient = Color(0xFF702256)  // Plum Nocturne
}

private val BeatsDarkScheme = darkColorScheme(
    primary = BeatsColors.Chalk,
    onPrimary = BeatsColors.VoidBlack,
    secondary = BeatsColors.SignalGreen,
    onSecondary = BeatsColors.VoidBlack,
    background = BeatsColors.VoidBlack,
    onBackground = BeatsColors.Chalk,
    surface = BeatsColors.Obsidian,
    onSurface = BeatsColors.Chalk,
    surfaceVariant = BeatsColors.ObsidianElevated,
    onSurfaceVariant = BeatsColors.Ash,
    outline = BeatsColors.Hairline,
    error = BeatsColors.MutedRose,
)

@Composable
fun BeatsTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = BeatsDarkScheme,
        content = content,
    )
}
