package com.greendiary.beats.ui.screens

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Image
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
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.BuildConfig
import com.greendiary.beats.R
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.core.InstallLaunchResult
import com.greendiary.beats.core.UpdateChecker
import com.greendiary.beats.core.UpdateInfo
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
    onShowToast: (String) -> Unit,
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val settingsState by BeatsCoreHolder.audioSettings.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
    val folders = remember(libVer) { BeatsCoreHolder.core.listFolders() }
    val s = settingsState ?: return

    var activeTab by remember { mutableStateOf("Audio") }
    val lyricFontSp = s.lyricsFontSp.roundToInt().coerceIn(14, 34)
    val lyricAlignCenter = s.lyricsAlignCenter
    val lyricOffsetSec = s.lyricsOffsetSec
    var checkingUpdate by remember { mutableStateOf(false) }
    var downloadingUpdate by remember { mutableStateOf(false) }
    var downloadProgress by remember { mutableStateOf(0f) }
    var updateInfo by remember { mutableStateOf<UpdateInfo?>(null) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 14.dp),
    ) {
        item {
            Text(
                text = "Settings",
                color = BeatsColors.Chalk,
                fontSize = 24.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.4).sp,
                modifier = Modifier.padding(bottom = 12.dp),
            )
            LazyRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(bottom = 14.dp),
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
                    // Annotated Screenshot 7: removed descriptive subtitles & removed 10-Band EQ shortcut row
                    SettingToggleRow(
                        label = "Gapless playback",
                        checked = s.gapless,
                        onCheckedChange = {
                            BeatsCoreHolder.core.updateAudioSettings(s.copy(gapless = it))
                            BeatsCoreHolder.refreshEqAndSettings()
                        },
                    )
                    val levelingOn = s.loudnessMode != FfiLoudnessMode.OFF
                    SettingToggleRow(
                        label = "Loudness leveling",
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
                            modifier = Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 10.dp),
                            horizontalArrangement = Arrangement.spacedBy(7.dp),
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
                        modifier = Modifier.fillMaxWidth().padding(vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Crossfade duration", color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                            Text(
                                text = "${s.crossfadeSec.roundToInt()} seconds (0–12 s)",
                                color = BeatsColors.Ash,
                                fontSize = 13.sp,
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
                            modifier = Modifier.width(124.dp),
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
                    // Annotated Screenshot 9: removed "Restore last track and timestamp" subtitle
                    SettingToggleRow(
                        label = "Resume playback queue on startup",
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
                    Spacer(Modifier.height(16.dp))
                    Text(
                        text = "Watched Folders (${folders.size})",
                        color = BeatsColors.Chalk,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.padding(bottom = 10.dp),
                    )
                    if (folders.isEmpty()) {
                        Text(
                            text = "No folders added yet. Tap + Add Folder to scan your music.",
                            color = BeatsColors.Ash,
                            fontSize = 13.5.sp,
                        )
                    }
                }
                items(folders, key = { it.path }) { f ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 8.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(BeatsColors.RowDarkBg)
                            .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                            .padding(13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                            Text(
                                text = f.path,
                                color = BeatsColors.Chalk,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = "${f.trackCount} tracks",
                                color = BeatsColors.Ash,
                                fontSize = 12.5.sp,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                        BeatsPill(
                            label = "Remove",
                            small = true,
                            textColorOverride = BeatsColors.MutedRose,
                            onClick = {
                                BeatsCoreHolder.unregisterSafFolder(f.path)
                                runCatching { BeatsCoreHolder.core.removeFolder(f.path) }
                                BeatsCoreHolder.refreshLibrary()
                            },
                        )
                    }
                }
            }

            "Lyrics" -> {
                item {
                    // Annotated Screenshot 10: removed "LRCLIB with Unison fallback", "Synced lyrics layout",
                    // and "Scoped Storage safe (no All Files Access required)"
                    SettingToggleRow(
                        label = "Auto-fetch synced lyrics",
                        checked = s.autoFetchLyrics,
                        onCheckedChange = {
                            BeatsCoreHolder.core.updateAudioSettings(s.copy(autoFetchLyrics = it))
                            BeatsCoreHolder.refreshEqAndSettings()
                        },
                    )
                    // Font size
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Font size", color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                            Text("$lyricFontSp sp", color = BeatsColors.Ash, fontSize = 13.sp, modifier = Modifier.padding(top = 2.dp))
                        }
                        BeatsSlimSlider(
                            value = lyricFontSp.toFloat(),
                            valueRange = 16f..30f,
                            onValueChange = {
                                BeatsCoreHolder.core.updateAudioSettings(s.copy(lyricsFontSp = it.roundToInt().toFloat()))
                                BeatsCoreHolder.refreshEqAndSettings()
                            },
                            modifier = Modifier.width(124.dp),
                        )
                    }
                    HorizontalDivider(color = Color(0x0FFFFFFF))
                    // Alignment
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "Text alignment",
                            color = BeatsColors.ChalkSoft,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.weight(1f),
                        )
                        Row(
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(BeatsColors.TileBg)
                                .padding(3.dp),
                            horizontalArrangement = Arrangement.spacedBy(3.dp),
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
                        modifier = Modifier.fillMaxWidth().padding(vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Default sync offset", color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                            Text(
                                text = String.format(Locale.US, "%+.1f s", lyricOffsetSec),
                                color = BeatsColors.Ash,
                                fontSize = 13.sp,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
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
                    Column(modifier = Modifier.padding(top = 13.dp)) {
                        Text(
                            text = "Save mode",
                            color = BeatsColors.ChalkSoft,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.padding(bottom = 10.dp),
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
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
                        modifier = Modifier.fillMaxWidth().padding(vertical = 14.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        // Legacy Windows Beats app icon (Annotated Screenshot 11)
                        Image(
                            painter = painterResource(id = R.drawable.ic_beats_logo),
                            contentDescription = "Beats Logo",
                            contentScale = ContentScale.Fit,
                            modifier = Modifier
                                .size(64.dp)
                                .clip(RoundedCornerShape(16.dp)),
                        )
                        Spacer(Modifier.height(12.dp))
                        Text("Beats for Android", color = BeatsColors.Chalk, fontSize = 20.sp, fontWeight = FontWeight.Bold)
                        // "· Rust beats-core + Jetpack Compose" removed per Annotated Screenshot 11
                        Text(
                            text = "v${BuildConfig.VERSION_NAME}",
                            color = BeatsColors.Ash,
                            fontSize = 14.sp,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 3.dp),
                        )
                        Spacer(Modifier.height(14.dp))
                        // Check for Updates + Open GitHub side-by-side
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            BeatsPill(
                                label = if (checkingUpdate) "Checking..." else "Check for Updates",
                                selected = true,
                                small = true,
                                onClick = {
                                    if (!checkingUpdate) {
                                        checkingUpdate = true
                                        scope.launch {
                                            val res = UpdateChecker.checkLatest()
                                            updateInfo = res.getOrNull()
                                            if (res.isFailure) {
                                                onShowToast("Could not check for updates")
                                            }
                                            checkingUpdate = false
                                        }
                                    }
                                },
                            )
                            BeatsPill(
                                label = "Open GitHub",
                                small = true,
                                onClick = {
                                    runCatching {
                                        ctx.startActivity(
                                            Intent(Intent.ACTION_VIEW, Uri.parse(UpdateChecker.GITHUB_REPO_URL))
                                        )
                                    }
                                },
                            )
                        }
                        updateInfo?.let { info ->
                            Spacer(Modifier.height(10.dp))
                            Text(
                                text = when {
                                    !info.hasAndroidRelease -> "No Android release published yet"
                                    info.isNewer -> "Update available: ${info.latestTag}"
                                    else -> "You're up to date (${info.latestTag})"
                                },
                                color = if (info.isNewer) BeatsColors.SignalGreen else BeatsColors.Ash,
                                fontSize = 13.5.sp,
                                textAlign = TextAlign.Center,
                            )
                            if (info.isNewer) {
                                Spacer(Modifier.height(10.dp))
                                Row(
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    val apkUrl = info.apkDownloadUrl
                                    if (apkUrl != null) {
                                        val pct = (downloadProgress * 100f).roundToInt().coerceIn(0, 100)
                                        BeatsPill(
                                            label = if (downloadingUpdate) "Downloading $pct%" else "Download & Install",
                                            selected = true,
                                            small = true,
                                            onClick = {
                                                if (!downloadingUpdate) {
                                                    downloadingUpdate = true
                                                    downloadProgress = 0f
                                                    scope.launch {
                                                        val dlRes = UpdateChecker.downloadApk(
                                                            context = ctx,
                                                            downloadUrl = apkUrl,
                                                            expectedSize = info.apkSizeBytes,
                                                            onProgress = { p -> downloadProgress = p },
                                                        )
                                                        downloadingUpdate = false
                                                        dlRes.onSuccess { apkFile ->
                                                            when (UpdateChecker.installApk(ctx, apkFile)) {
                                                                InstallLaunchResult.LAUNCHED_INSTALLER ->
                                                                    onShowToast("Opening Android installer…")
                                                                InstallLaunchResult.NEEDS_UNKNOWN_SOURCES_PERMISSION ->
                                                                    onShowToast("Allow Beats to install updates, then tap Download & Install again")
                                                                InstallLaunchResult.FAILED ->
                                                                    onShowToast("Could not launch installer; use View Release")
                                                            }
                                                        }.onFailure { err ->
                                                            onShowToast("Download failed: ${err.message ?: "network error"}")
                                                        }
                                                    }
                                                }
                                            },
                                        )
                                    }
                                    BeatsPill(
                                        label = "View Release",
                                        small = true,
                                        onClick = {
                                            runCatching {
                                                ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(info.htmlUrl)))
                                            }
                                        },
                                    )
                                }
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
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text("Legal & Licensing", color = BeatsColors.Chalk, fontSize = 14.5.sp, fontWeight = FontWeight.Bold)
                        Text(
                            text = "MIT License — free and open-source software distributed without warranty.",
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
                        )
                        Text(
                            text = "Native Codecs: FLAC, ALAC, WAV, AIFF, MP3, AAC, Vorbis, Opus (Symphonia + Opus-Pure + Oboe/AAudio).",
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
                        )
                        Text(
                            text = "Privacy: Library index, history, and lyrics caches stay strictly on-device.",
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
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
    desc: String? = null,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label, color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
            if (!desc.isNullOrBlank()) {
                Text(desc, color = BeatsColors.Ash, fontSize = 13.sp, modifier = Modifier.padding(top = 2.dp))
            }
        }
        BeatsTogglePill(checked = checked, onCheckedChange = onCheckedChange)
    }
    HorizontalDivider(color = Color(0x0FFFFFFF))
}

@Composable
private fun AlignOption(label: String, selected: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(if (selected) BeatsColors.Chalk else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 5.dp),
    ) {
        Text(
            text = label,
            color = if (selected) BeatsColors.VoidBlack else BeatsColors.Ash,
            fontSize = 12.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
private fun OffsetBtn(label: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(7.dp))
            .background(BeatsColors.PillInactive)
            .clickable(onClick = onClick)
            .padding(horizontal = 9.dp, vertical = 5.dp),
    ) {
        Text(label, color = BeatsColors.ChalkSoft, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold)
    }
}
