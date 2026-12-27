package com.greendiary.beats.ui.screens

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.core.ReleaseUpdateInfo
import com.greendiary.beats.core.UpdateChecker
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.BeatsSlimSlider
import com.greendiary.beats.ui.components.BeatsTogglePill
import com.greendiary.beats.ui.theme.BeatsColors
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.FfiLoudnessMode
import java.util.Locale
import kotlin.math.roundToInt

private val SettingsSubTabs = listOf("Audio", "Equalizer", "Library", "Lyrics", "About")

@Composable
fun SettingsScreen(
    onPickFolder: () -> Unit,
    onOpenEqSheet: () -> Unit,
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val settingsState by BeatsCoreHolder.audioSettings.collectAsState()
    val eqState by BeatsCoreHolder.eqState.collectAsState()
    val s = settingsState ?: return

    var activeTab by remember { mutableStateOf("Audio") }
    val lyricFontSp = s.lyricsFontSp.roundToInt().coerceIn(14, 34)
    val lyricAlignCenter = s.lyricsAlignCenter
    val lyricOffsetSec = s.lyricsOffsetSec
    var checkingUpdate by remember { mutableStateOf(false) }
    var updateInfo by remember { mutableStateOf<ReleaseUpdateInfo?>(null) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 16.dp),
    ) {
        item {
            Text(
                text = "Settings",
                color = BeatsColors.Chalk,
                fontSize = 21.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.4).sp,
                modifier = Modifier.padding(bottom = 10.dp),
            )
            LazyRow(
                horizontalArrangement = Arrangement.spacedBy(7.dp),
                modifier = Modifier.padding(bottom = 12.dp),
            ) {
                items(SettingsSubTabs) { tab ->
                    BeatsPill(
                        label = tab,
                        selected = activeTab == tab,
                        small = true,
                        onClick = { activeTab = tab },
                    )
                }
            }
        }

        when (activeTab) {
            "Audio" -> {
                item {
                    SettingToggleRow(
                        label = "Gapless playback",
                        desc = "Preload next track into Oboe ring buffer",
                        checked = s.gapless,
                        onCheckedChange = {
                            BeatsCoreHolder.core.updateAudioSettings(s.copy(gapless = it))
                            BeatsCoreHolder.refreshEqAndSettings()
                        },
                    )
                    val levelingOn = s.loudnessMode != FfiLoudnessMode.OFF
                    SettingToggleRow(
                        label = "Loudness leveling",
                        desc = "ReplayGain + Smart LUFS normalization",
                        checked = levelingOn,
                        onCheckedChange = { on ->
                            BeatsCoreHolder.core.updateAudioSettings(
                                s.copy(loudnessMode = if (on) FfiLoudnessMode.SMART_LUFS else FfiLoudnessMode.OFF)
                            )
                            BeatsCoreHolder.refreshEqAndSettings()
                        },
                    )
                    if (levelingOn) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            listOf(
                                FfiLoudnessMode.REPLAY_GAIN_TRACK to "RG Track",
                                FfiLoudnessMode.REPLAY_GAIN_ALBUM to "RG Album",
                                FfiLoudnessMode.SMART_LUFS to "Smart LUFS",
                            ).forEach { (mode, lbl) ->
                                BeatsPill(
                                    label = lbl,
                                    selected = s.loudnessMode == mode,
                                    small = true,
                                    onClick = {
                                        BeatsCoreHolder.core.updateAudioSettings(s.copy(loudnessMode = mode))
                                        BeatsCoreHolder.refreshEqAndSettings()
                                    },
                                )
                            }
                        }
                    }
                    // Crossfade duration row
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Crossfade duration", color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Text(
                                text = "${s.crossfadeSec.roundToInt()} seconds (0–12 s)",
                                color = BeatsColors.Ash,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                        BeatsSlimSlider(
                            value = s.crossfadeSec,
                            valueRange = 0f..12f,
                            onValueChange = {
                                BeatsCoreHolder.core.updateAudioSettings(s.copy(crossfadeSec = it.roundToInt().toFloat()))
                                BeatsCoreHolder.refreshEqAndSettings()
                            },
                            modifier = Modifier.width(116.dp),
                        )
                    }
                    HorizontalDivider(color = Color(0x0FFFFFFF))
                    // 10-Band EQ shortcut row
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("10-Band Parametric EQ", color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Text(
                                text = if (eqState?.enabled == true) "${eqState?.presetName ?: "Custom"} preset active" else "Bypassed",
                                color = BeatsColors.Ash,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                        BeatsPill(
                            label = "Open EQ",
                            selected = true,
                            small = true,
                            onClick = onOpenEqSheet,
                        )
                    }
                }
            }

            "Equalizer" -> {
                item {
                    EqualizerContent()
                }
            }

            "Library" -> {
                item {
                    SettingToggleRow(
                        label = "Resume playback queue on startup",
                        desc = "Restore last track and timestamp",
                        checked = s.resumeSessionOnStart,
                        onCheckedChange = {
                            BeatsCoreHolder.core.updateAudioSettings(s.copy(resumeSessionOnStart = it))
                            BeatsCoreHolder.refreshEqAndSettings()
                        },
                    )
                    Spacer(Modifier.height(14.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        BeatsPill(
                            label = "Rescan All Folders",
                            selected = true,
                            onClick = { BeatsCoreHolder.core.startRescan() },
                        )
                        BeatsPill(
                            label = "+ Add Folder",
                            onClick = onPickFolder,
                        )
                    }
                }
            }

            "Lyrics" -> {
                item {
                    SettingToggleRow(
                        label = "Auto-fetch synced lyrics",
                        desc = "LRCLIB with Unison fallback",
                        checked = s.autoFetchLyrics,
                        onCheckedChange = {
                            BeatsCoreHolder.core.updateAudioSettings(s.copy(autoFetchLyrics = it))
                            BeatsCoreHolder.refreshEqAndSettings()
                        },
                    )
                    // Font size
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Font size", color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Text("$lyricFontSp sp", color = BeatsColors.Ash, fontSize = 11.sp, modifier = Modifier.padding(top = 2.dp))
                        }
                        BeatsSlimSlider(
                            value = lyricFontSp.toFloat(),
                            valueRange = 16f..30f,
                            onValueChange = {
                                BeatsCoreHolder.core.updateAudioSettings(s.copy(lyricsFontSp = it.roundToInt().toFloat()))
                                BeatsCoreHolder.refreshEqAndSettings()
                            },
                            modifier = Modifier.width(116.dp),
                        )
                    }
                    HorizontalDivider(color = Color(0x0FFFFFFF))
                    // Alignment
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Text alignment", color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Text("Synced lyrics layout", color = BeatsColors.Ash, fontSize = 11.sp, modifier = Modifier.padding(top = 2.dp))
                        }
                        Row(
                            modifier = Modifier
                                .clip(RoundedCornerShape(7.dp))
                                .background(BeatsColors.TileBg)
                                .padding(2.dp),
                            horizontalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            AlignOption("Left", !lyricAlignCenter) {
                                BeatsCoreHolder.core.updateAudioSettings(s.copy(lyricsAlignCenter = false))
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                            AlignOption("Center", lyricAlignCenter) {
                                BeatsCoreHolder.core.updateAudioSettings(s.copy(lyricsAlignCenter = true))
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                        }
                    }
                    HorizontalDivider(color = Color(0x0FFFFFFF))
                    // Default sync offset
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Default sync offset", color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Text(
                                text = String.format(Locale.US, "%+.1f s", lyricOffsetSec),
                                color = BeatsColors.Ash,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            OffsetBtn("-0.5s") {
                                BeatsCoreHolder.core.setLyricsOffsetSec((lyricOffsetSec - 0.5f).coerceIn(-5f, 5f))
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                            OffsetBtn("0s") {
                                BeatsCoreHolder.core.setLyricsOffsetSec(0f)
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                            OffsetBtn("+0.5s") {
                                BeatsCoreHolder.core.setLyricsOffsetSec((lyricOffsetSec + 0.5f).coerceIn(-5f, 5f))
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                        }
                    }
                    HorizontalDivider(color = Color(0x0FFFFFFF))
                    // Save mode
                    Column(modifier = Modifier.padding(top = 12.dp)) {
                        Text("Save mode", color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                        Text(
                            text = "Scoped Storage safe (no All Files Access required)",
                            color = BeatsColors.Ash,
                            fontSize = 11.sp,
                            modifier = Modifier.padding(top = 2.dp, bottom = 8.dp),
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                            BeatsPill(
                                label = ".lrc Sidecar",
                                selected = s.lyricsSaveSidecar,
                                small = true,
                                onClick = {
                                    BeatsCoreHolder.core.updateAudioSettings(s.copy(lyricsSaveSidecar = true))
                                    BeatsCoreHolder.refreshEqAndSettings()
                                },
                            )
                            BeatsPill(
                                label = "App Cache",
                                selected = !s.lyricsSaveSidecar,
                                small = true,
                                onClick = {
                                    BeatsCoreHolder.core.updateAudioSettings(s.copy(lyricsSaveSidecar = false))
                                    BeatsCoreHolder.refreshEqAndSettings()
                                },
                            )
                        }
                    }
                }
            }

            "About" -> {
                item {
                    Column(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Box(
                            modifier = Modifier
                                .size(48.dp)
                                .clip(RoundedCornerShape(14.dp))
                                .background(BeatsColors.Chalk),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.MusicNote,
                                contentDescription = null,
                                tint = BeatsColors.VoidBlack,
                                modifier = Modifier.size(26.dp),
                            )
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Beats for Android", color = BeatsColors.Chalk, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                        Text(
                            text = "v2.0.5-android-v1 · Rust beats-core + Jetpack Compose",
                            color = BeatsColors.Ash,
                            fontSize = 12.sp,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 3.dp),
                        )
                        Spacer(Modifier.height(12.dp))
                        BeatsPill(
                            label = if (checkingUpdate) "Checking..." else "Check for Updates",
                            selected = true,
                            small = true,
                            onClick = {
                                if (!checkingUpdate) {
                                    checkingUpdate = true
                                    scope.launch {
                                        updateInfo = UpdateChecker.checkLatest("2.0.5").getOrNull()
                                        checkingUpdate = false
                                    }
                                }
                            },
                        )
                        updateInfo?.let { info ->
                            Spacer(Modifier.height(10.dp))
                            Text(
                                text = if (info.hasUpdate) "Update available: ${info.latestTag}" else "You're up to date (${info.latestTag})",
                                color = if (info.hasUpdate) BeatsColors.SignalGreen else BeatsColors.Ash,
                                fontSize = 12.sp,
                            )
                            val url = info.apkDownloadUrl ?: info.releaseUrl
                            if (info.hasUpdate && url != null) {
                                Spacer(Modifier.height(6.dp))
                                BeatsPill(
                                    label = "Download APK",
                                    small = true,
                                    onClick = {
                                        ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                                    },
                                )
                            }
                        }
                    }

                    Spacer(Modifier.height(8.dp))

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .background(BeatsColors.RowDarkBg)
                            .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(7.dp),
                    ) {
                        Text("Legal & Licensing", color = BeatsColors.Chalk, fontSize = 12.sp, fontWeight = FontWeight.Bold)
                        Text(
                            text = "MIT License — free and open-source software distributed without warranty.",
                            color = BeatsColors.Ash,
                            fontSize = 11.sp,
                        )
                        Text(
                            text = "Native Codecs: FLAC, ALAC, WAV, AIFF, MP3, AAC, Vorbis, Opus (Symphonia + Opus-Pure + Oboe/AAudio).",
                            color = BeatsColors.Ash,
                            fontSize = 11.sp,
                        )
                        Text(
                            text = "Privacy: Library index, history, and lyrics caches stay strictly on-device.",
                            color = BeatsColors.Ash,
                            fontSize = 11.sp,
                        )
                    }
                }
            }
        }

        item { Spacer(Modifier.height(14.dp)) }
    }
}

@Composable
private fun SettingToggleRow(
    label: String,
    desc: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label, color = BeatsColors.ChalkSoft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            Text(desc, color = BeatsColors.Ash, fontSize = 11.sp, modifier = Modifier.padding(top = 2.dp))
        }
        BeatsTogglePill(checked = checked, onCheckedChange = onCheckedChange)
    }
    HorizontalDivider(color = Color(0x0FFFFFFF))
}

@Composable
private fun AlignOption(label: String, selected: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(5.dp))
            .background(if (selected) BeatsColors.Chalk else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 4.dp),
    ) {
        Text(
            text = label,
            color = if (selected) BeatsColors.VoidBlack else BeatsColors.Ash,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
private fun OffsetBtn(label: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(BeatsColors.PillInactive)
            .clickable(onClick = onClick)
            .padding(horizontal = 7.dp, vertical = 4.dp),
    ) {
        Text(label, color = BeatsColors.ChalkSoft, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    }
}
