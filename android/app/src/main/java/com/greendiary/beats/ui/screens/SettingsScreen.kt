package com.greendiary.beats.ui.screens

import androidx.compose.ui.res.stringResource
import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.runtime.produceState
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
import com.greendiary.beats.core.BeatsDiagnostics
import com.greendiary.beats.core.LibraryRepository
import com.greendiary.beats.core.InstallLaunchResult
import com.greendiary.beats.core.UpdateChecker
import com.greendiary.beats.core.UpdateInfo
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.LocalBottomChromePadding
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
    val exportBackupLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri != null) {
            scope.launch {
                val res = BeatsCoreHolder.exportBackupJson()
                res.onSuccess { json ->
                    runCatching {
                        ctx.contentResolver.openOutputStream(uri)?.use { out ->
                            out.write(json.toByteArray(Charsets.UTF_8))
                        }
                    }.onSuccess {
                        onShowToast("Backup exported")
                    }.onFailure {
                        onShowToast("Could not write backup file")
                    }
                }.onFailure {
                    onShowToast("Backup export failed")
                }
            }
        }
    }
    val importBackupLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            scope.launch {
                val raw = runCatching {
                    ctx.contentResolver.openInputStream(uri)?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
                }.getOrNull()
                if (raw.isNullOrBlank()) {
                    onShowToast("Could not read backup file")
                } else {
                    BeatsCoreHolder.importBackupJson(raw)
                        .onSuccess { sum ->
                            onShowToast("Restored ${sum.playlistsRestored} playlists & ${sum.favoritesRestored} favorites")
                        }
                        .onFailure {
                            onShowToast("Invalid backup file")
                        }
                }
            }
        }
    }
    val settingsState by BeatsCoreHolder.audioSettings.collectAsState()
    val offlineLyricsOnly by BeatsCoreHolder.offlineLyricsOnly.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
    val folders by produceState(initialValue = emptyList(), libVer) { value = LibraryRepository.listFolders() }
    val s = settingsState ?: return

    var activeTab by remember { mutableStateOf("Audio") }
    val lyricFontSp = s.lyricsFontSp.roundToInt().coerceIn(14, 34)
    val lyricAlignCenter = s.lyricsAlignCenter
    val lyricOffsetSec = s.lyricsOffsetSec
    var checkingUpdate by remember { mutableStateOf(false) }
    var downloadingUpdate by remember { mutableStateOf(false) }
    var downloadProgress by remember { mutableStateOf(0f) }
    var updateInfo by remember { mutableStateOf<UpdateInfo?>(null) }

    val bottomInset = LocalBottomChromePadding.current
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 14.dp + bottomInset),
    ) {
        item {
            Text(
                text = stringResource(R.string.ui_settings),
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
                items(SettingsSubTabs, key = { it }) { tab ->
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
                        label = stringResource(R.string.ui_gapless_playback),
                        checked = s.gapless,
                        onCheckedChange = {
                            val updated = s.copy(gapless = it)
                            BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                core.updateAudioSettings(updated)
                            }
                        },
                    )
                    SettingToggleRow(
                        label = stringResource(R.string.ui_downmix_to_mono),
                        checked = s.mono,
                        onCheckedChange = {
                            val updated = s.copy(mono = it)
                            BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                core.updateAudioSettings(updated)
                            }
                        },
                    )
                    val levelingOn = s.loudnessMode != FfiLoudnessMode.OFF
                    SettingToggleRow(
                        label = stringResource(R.string.ui_loudness_leveling),
                        checked = levelingOn,
                        onCheckedChange = { on ->
                            val updated = s.copy(loudnessMode = if (on) FfiLoudnessMode.SMART_LUFS else FfiLoudnessMode.OFF)
                            BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                core.updateAudioSettings(updated)
                            }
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
                                        val updated = s.copy(loudnessMode = mode)
                                        BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                            core.updateAudioSettings(updated)
                                        }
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
                            Text(stringResource(R.string.ui_crossfade_duration), color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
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
                                val updated = s.copy(crossfadeSec = it.roundToInt().toFloat())
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.updateAudioSettings(updated)
                                }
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
                    SettingToggleRow(
                        label = stringResource(R.string.ui_resume_playback_queue_on_startup),
                        checked = s.resumeSessionOnStart,
                        onCheckedChange = {
                            val updated = s.copy(resumeSessionOnStart = it)
                            BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                core.updateAudioSettings(updated)
                            }
                        },
                    )
                    Spacer(Modifier.height(14.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        BeatsPill(
                            label = stringResource(R.string.ui_rescan_all_folders),
                            selected = true,
                            onClick = { BeatsCoreHolder.runCoreWrite("Settings") { core -> core.startRescan() } },
                        )
                        BeatsPill(
                            label = stringResource(R.string.ui_add_folder),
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
                            text = stringResource(R.string.ui_no_folders_added_yet_tap_add_folder_to_sca),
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
                            label = stringResource(R.string.ui_remove),
                            small = true,
                            textColorOverride = BeatsColors.MutedRose,
                            onClick = {
                                BeatsCoreHolder.unregisterSafFolder(f.path)
                                BeatsCoreHolder.runCoreWrite("Folder", afterWrite = { BeatsCoreHolder.refreshLibrary() }) { core ->
                                    core.removeFolder(f.path)
                                }
                            },
                        )
                    }
                }
            }

            "Lyrics" -> {
                item {
                    SettingToggleRow(
                        label = stringResource(R.string.ui_offline_only_lyrics_never_query_online),
                        checked = offlineLyricsOnly,
                        onCheckedChange = { BeatsCoreHolder.setOfflineLyricsOnly(it) },
                    )
                    SettingToggleRow(
                        label = stringResource(R.string.ui_auto_fetch_synced_lyrics),
                        checked = s.autoFetchLyrics && !offlineLyricsOnly,
                        onCheckedChange = {
                            if (offlineLyricsOnly) {
                                onShowToast("Disable Offline-only lyrics first")
                            } else {
                                val updated = s.copy(autoFetchLyrics = it)
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.updateAudioSettings(updated)
                                }
                            }
                        },
                    )
                    Text(
                        text = stringResource(R.string.ui_privacy_when_online_lyrics_are_enabled_onl),
                        color = BeatsColors.Ash,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(top = 6.dp, bottom = 8.dp),
                    )
                    // Font size
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(stringResource(R.string.ui_font_size), color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                            Text("$lyricFontSp sp", color = BeatsColors.Ash, fontSize = 13.sp, modifier = Modifier.padding(top = 2.dp))
                        }
                        BeatsSlimSlider(
                            value = lyricFontSp.toFloat(),
                            valueRange = 16f..30f,
                            onValueChange = {
                                val updated = s.copy(lyricsFontSp = it.roundToInt().toFloat())
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.updateAudioSettings(updated)
                                }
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
                            text = stringResource(R.string.ui_text_alignment),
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
                            AlignOption(stringResource(R.string.ui_left), !lyricAlignCenter) {
                                val updated = s.copy(lyricsAlignCenter = false)
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.updateAudioSettings(updated)
                                }
                            }
                            AlignOption(stringResource(R.string.ui_center), lyricAlignCenter) {
                                val updated = s.copy(lyricsAlignCenter = true)
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.updateAudioSettings(updated)
                                }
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
                            Text(stringResource(R.string.ui_default_sync_offset), color = BeatsColors.ChalkSoft, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                            Text(
                                text = String.format(Locale.US, "%+.1f s", lyricOffsetSec),
                                color = BeatsColors.Ash,
                                fontSize = 13.sp,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            OffsetBtn("-0.5s") {
                                val next = (lyricOffsetSec - 0.5f).coerceIn(-5f, 5f)
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.setLyricsOffsetSec(next)
                                }
                            }
                            OffsetBtn("0s") {
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.setLyricsOffsetSec(0f)
                                }
                            }
                            OffsetBtn("+0.5s") {
                                val next = (lyricOffsetSec + 0.5f).coerceIn(-5f, 5f)
                                BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                    core.setLyricsOffsetSec(next)
                                }
                            }
                        }
                    }
                    HorizontalDivider(color = Color(0x0FFFFFFF))
                    // Save mode
                    Column(modifier = Modifier.padding(top = 13.dp)) {
                        Text(
                            text = stringResource(R.string.ui_save_mode),
                            color = BeatsColors.ChalkSoft,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.padding(bottom = 10.dp),
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            BeatsPill(
                                label = stringResource(R.string.ui_lrc_sidecar),
                                selected = s.lyricsSaveSidecar,
                                small = true,
                                onClick = {
                                    val updated = s.copy(lyricsSaveSidecar = true)
                                    BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                        core.updateAudioSettings(updated)
                                    }
                                },
                            )
                            BeatsPill(
                                label = stringResource(R.string.ui_app_cache),
                                selected = !s.lyricsSaveSidecar,
                                small = true,
                                onClick = {
                                    val updated = s.copy(lyricsSaveSidecar = false)
                                    BeatsCoreHolder.runCoreWrite("Settings", afterWrite = { BeatsCoreHolder.refreshEqAndSettings() }) { core ->
                                        core.updateAudioSettings(updated)
                                    }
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
                        // Beats app icon
                        Image(
                            painter = painterResource(id = R.drawable.ic_beats_logo),
                            contentDescription = stringResource(R.string.ui_beats_logo),
                            contentScale = ContentScale.Fit,
                            modifier = Modifier
                                .size(64.dp)
                                .clip(RoundedCornerShape(16.dp)),
                        )
                        Spacer(Modifier.height(12.dp))
                        Text(stringResource(R.string.ui_beats_for_android), color = BeatsColors.Chalk, fontSize = 20.sp, fontWeight = FontWeight.Bold)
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
                            if (BuildConfig.ENABLE_SELF_UPDATER) {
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
                            }
                            BeatsPill(
                                label = stringResource(R.string.ui_open_github),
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
                        if (BuildConfig.ENABLE_SELF_UPDATER) updateInfo?.let { info ->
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
                                                            expectedSha256 = info.apkSha256,
                                                            onProgress = { p -> downloadProgress = p },
                                                        )
                                                        downloadingUpdate = false
                                                        dlRes.onSuccess { apkFile ->
                                                            when (UpdateChecker.installApk(ctx, apkFile)) {
                                                                InstallLaunchResult.LAUNCHED_INSTALLER ->
                                                                    onShowToast("Opening Android installer…")
                                                                InstallLaunchResult.NEEDS_UNKNOWN_SOURCES_PERMISSION ->
                                                                    onShowToast("Allow Beats to install updates, then tap Download & Install again")
                                                                InstallLaunchResult.VERIFICATION_FAILED ->
                                                                    onShowToast("Update verification failed — APK rejected")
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
                                        label = stringResource(R.string.ui_view_release),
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
                        Text(stringResource(R.string.ui_legal_licensing), color = BeatsColors.Chalk, fontSize = 14.5.sp, fontWeight = FontWeight.Bold)
                        Text(
                            text = stringResource(R.string.ui_mit_license_free_and_open_source_software),
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
                        )
                        Text(
                            text = stringResource(R.string.ui_native_codecs_flac_alac_wav_aiff_mp3_aac_v),
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
                        )
                        Text(
                            text = stringResource(R.string.ui_privacy_library_index_history_diagnostics),
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
                        )
                        Spacer(Modifier.height(4.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            BeatsPill(
                                label = stringResource(R.string.ui_export_backup),
                                selected = true,
                                small = true,
                                onClick = { exportBackupLauncher.launch("beats_backup.json") },
                            )
                            BeatsPill(
                                label = stringResource(R.string.ui_import_backup),
                                small = true,
                                onClick = { importBackupLauncher.launch(arrayOf("application/json", "*/*")) },
                            )
                        }
                        Spacer(Modifier.height(4.dp))
                        BeatsPill(
                            label = stringResource(R.string.ui_export_diagnostics),
                            small = true,
                            onClick = {
                                val res = BeatsDiagnostics.exportAndShare(ctx, BeatsCoreHolder.buildDiagnosticsSummary())
                                if (res.isFailure) {
                                    onShowToast("Could not export diagnostics")
                                }
                            },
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
