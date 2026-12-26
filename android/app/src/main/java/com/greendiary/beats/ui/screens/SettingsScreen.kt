package com.greendiary.beats.ui.screens

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.BuildConfig
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.core.ReleaseUpdateInfo
import com.greendiary.beats.core.UpdateChecker
import com.greendiary.beats.ui.theme.BeatsColors
import kotlinx.coroutines.launch
import java.util.Locale

@Composable
fun SettingsScreen(onPickFolder: () -> Unit) {
    val settings by BeatsCoreHolder.audioSettings.collectAsState()
    val cur = settings ?: return
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var checkingUpdate by remember { mutableStateOf(false) }
    var updateInfo by remember { mutableStateOf<ReleaseUpdateInfo?>(null) }
    var updateError by remember { mutableStateOf<String?>(null) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.Canvas)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 14.dp)
            .padding(bottom = 120.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text("Settings", color = Color.White, fontSize = 26.sp, fontWeight = FontWeight.Bold)

        // Playback Engine Card
        SettingsCard("Playback Engine (Rust + Oboe)") {
            SettingsToggleRow(
                title = "Gapless Playback",
                subtitle = "Preload next track for seamless transitions",
                checked = cur.gapless,
                onCheckedChange = {
                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(gapless = it))
                    BeatsCoreHolder.refreshEqAndSettings()
                },
            )
            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("Crossfade", color = Color.White, fontSize = 14.sp)
                Text(String.format(Locale.US, "%.1f s", cur.crossfadeSec), color = BeatsColors.Green, fontSize = 13.sp)
            }
            Slider(
                value = cur.crossfadeSec,
                onValueChange = {
                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(crossfadeSec = it))
                    BeatsCoreHolder.refreshEqAndSettings()
                },
                valueRange = 0f..12f,
                colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = BeatsColors.Green),
            )
            SettingsToggleRow(
                title = "Resume Session on Launch",
                subtitle = "Restore last track, queue & timestamp",
                checked = cur.resumeSessionOnStart,
                onCheckedChange = {
                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(resumeSessionOnStart = it))
                    BeatsCoreHolder.refreshEqAndSettings()
                },
            )
        }

        // Lyrics Card
        SettingsCard("Synced Lyrics") {
            SettingsToggleRow(
                title = "Auto-Fetch Online Lyrics",
                subtitle = "LRCLIB primary with automatic Unison fallback",
                checked = cur.autoFetchLyrics,
                onCheckedChange = {
                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(autoFetchLyrics = it))
                    BeatsCoreHolder.refreshEqAndSettings()
                },
            )
            Spacer(Modifier.height(8.dp))
            SettingsToggleRow(
                title = "Save Sidecar .lrc Files",
                subtitle = "Write fetched lyrics next to audio files",
                checked = cur.lyricsSaveSidecar,
                onCheckedChange = {
                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(lyricsSaveSidecar = it))
                    BeatsCoreHolder.refreshEqAndSettings()
                },
            )
        }

        // Library Card
        SettingsCard("Local Library") {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = onPickFolder,
                    colors = ButtonDefaults.buttonColors(containerColor = BeatsColors.Green, contentColor = Color.Black),
                ) { Text("Add Folder", fontWeight = FontWeight.Bold) }
                OutlinedButton(onClick = { BeatsCoreHolder.core.startRescan() }) {
                    Text("Rescan Now", color = Color.White)
                }
            }
        }

        // GitHub Releases Update Checker
        SettingsCard("Updates & About") {
            Text("Beats for Android · v${BuildConfig.VERSION_NAME}", color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Text("Rust beats-core + Oboe/AAudio + Jetpack Compose", color = BeatsColors.TextSecondary, fontSize = 12.sp)
            Spacer(Modifier.height(10.dp))
            Button(
                enabled = !checkingUpdate,
                onClick = {
                    checkingUpdate = true
                    updateError = null
                    scope.launch {
                        val res = UpdateChecker.checkLatest(BuildConfig.VERSION_NAME)
                        checkingUpdate = false
                        res.onSuccess { updateInfo = it }
                            .onFailure { updateError = it.message ?: "Check failed" }
                    }
                },
                colors = ButtonDefaults.buttonColors(containerColor = BeatsColors.Green, contentColor = Color.Black),
            ) {
                Text(if (checkingUpdate) "Checking GitHub..." else "Check for Updates", fontWeight = FontWeight.Bold)
            }
            updateError?.let { err ->
                Spacer(Modifier.height(6.dp))
                Text(err, color = BeatsColors.RoseCancel, fontSize = 12.sp)
            }
            updateInfo?.let { info ->
                Spacer(Modifier.height(8.dp))
                Text(
                    text = if (info.hasUpdate) "New release available: ${info.latestTag}" else "You're up to date (${info.latestTag})",
                    color = if (info.hasUpdate) BeatsColors.Green else BeatsColors.TextSecondary,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Spacer(Modifier.height(6.dp))
                OutlinedButton(
                    onClick = {
                        val targetUrl = info.apkDownloadUrl ?: info.releaseUrl
                        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(targetUrl)))
                    }
                ) {
                    Text(if (info.apkDownloadUrl != null) "Download APK" else "Open Release Page", color = Color.White)
                }
            }
        }
    }
}

@Composable
private fun SettingsCard(title: String, content: @Composable () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(BeatsColors.Card)
            .padding(16.dp),
    ) {
        Text(title, color = BeatsColors.Green, fontSize = 12.sp, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(10.dp))
        content()
    }
}

@Composable
private fun SettingsToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.Medium)
            Text(subtitle, color = BeatsColors.TextSecondary, fontSize = 12.sp)
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(checkedThumbColor = Color.Black, checkedTrackColor = BeatsColors.Green),
        )
    }
}
