package com.greendiary.beats.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiLoudnessMode
import java.util.Locale

private val BAND_LABELS = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")

@Composable
fun EqualizerScreen() {
    val eq by BeatsCoreHolder.eqState.collectAsState()
    val settings by BeatsCoreHolder.audioSettings.collectAsState()
    val presets = remember { BeatsCoreHolder.core.listEqPresets() }
    val curEq = eq ?: return

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.Canvas)
            .verticalScroll(rememberScrollState())
            .padding(bottom = 120.dp),
    ) {
        // Header + Master toggle
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column {
                Text("Equalizer & DSP", color = Color.White, fontSize = 26.sp, fontWeight = FontWeight.Bold)
                Text("10-Band RBJ Parametric · ${curEq.presetName}", color = BeatsColors.TextSecondary, fontSize = 12.sp)
            }
            Switch(
                checked = curEq.enabled,
                onCheckedChange = {
                    BeatsCoreHolder.core.setEqEnabled(it)
                    BeatsCoreHolder.refreshEqAndSettings()
                },
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Color.Black,
                    checkedTrackColor = BeatsColors.Green,
                ),
            )
        }

        // 14 Presets strip + Reset Flat
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedButton(
                onClick = {
                    BeatsCoreHolder.core.resetEqFlat()
                    BeatsCoreHolder.refreshEqAndSettings()
                },
            ) {
                Text("Reset Flat", fontSize = 12.sp, color = BeatsColors.TextPrimary)
            }
            presets.forEach { preset ->
                FilterChip(
                    selected = curEq.presetName == preset,
                    onClick = {
                        BeatsCoreHolder.core.applyEqPreset(preset)
                        BeatsCoreHolder.refreshEqAndSettings()
                    },
                    label = { Text(preset, fontSize = 12.sp) },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = BeatsColors.Green,
                        selectedLabelColor = Color.Black,
                    ),
                )
            }
        }

        Spacer(Modifier.height(10.dp))

        // Horizontally scrollable 10-band vertical sliders (46dp columns)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(BeatsColors.Card)
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 10.dp, vertical = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            curEq.gainsDb.take(10).forEachIndexed { idx, gain ->
                Column(
                    modifier = Modifier.width(46.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = String.format(Locale.US, "%+.0f", gain),
                        color = if (gain != 0f) BeatsColors.Green else BeatsColors.TextSecondary,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Spacer(Modifier.height(6.dp))
                    Box(
                        modifier = Modifier.height(170.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Slider(
                            value = gain,
                            onValueChange = {
                                BeatsCoreHolder.core.setEqBand(idx.toUInt(), it)
                                BeatsCoreHolder.refreshEqAndSettings()
                            },
                            valueRange = -12f..12f,
                            colors = SliderDefaults.colors(
                                thumbColor = Color.White,
                                activeTrackColor = BeatsColors.Green,
                                inactiveTrackColor = BeatsColors.Hairline,
                            ),
                            modifier = Modifier
                                .graphicsLayer {
                                    rotationZ = 270f
                                    transformOrigin = TransformOrigin(0.5f, 0.5f)
                                }
                                .layout { measurable, constraints ->
                                    val placeable = measurable.measure(
                                        Constraints(
                                            minWidth = constraints.minHeight,
                                            maxWidth = constraints.maxHeight,
                                            minHeight = constraints.minWidth,
                                            maxHeight = constraints.maxWidth,
                                        )
                                    )
                                    layout(placeable.height, placeable.width) {
                                        placeable.place(
                                            x = -(placeable.width - placeable.height) / 2,
                                            y = -(placeable.height - placeable.width) / 2,
                                        )
                                    }
                                }
                                .width(170.dp)
                                .height(40.dp),
                        )
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = BAND_LABELS.getOrElse(idx) { "" },
                        color = BeatsColors.TextSecondary,
                        fontSize = 11.sp,
                    )
                }
            }
        }

        Spacer(Modifier.height(14.dp))

        // Preamp & Bass Boost card
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(BeatsColors.Card)
                .padding(16.dp),
        ) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("Preamp", color = Color.White, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                Text(String.format(Locale.US, "%+.1f dB", curEq.preampDb), color = BeatsColors.Green, fontSize = 13.sp)
            }
            Slider(
                value = curEq.preampDb,
                onValueChange = {
                    BeatsCoreHolder.core.setPreampDb(it)
                    BeatsCoreHolder.refreshEqAndSettings()
                },
                valueRange = -12f..12f,
                colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = BeatsColors.Green),
            )
            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("Bass Boost", color = Color.White, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                Text("${curEq.bassBoostPct.toInt()}%", color = BeatsColors.Green, fontSize = 13.sp)
            }
            Slider(
                value = curEq.bassBoostPct,
                onValueChange = {
                    BeatsCoreHolder.core.setBassBoostPct(it)
                    BeatsCoreHolder.refreshEqAndSettings()
                },
                valueRange = 0f..100f,
                colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = BeatsColors.Green),
            )
        }

        Spacer(Modifier.height(14.dp))

        // Loudness Leveling card
        settings?.let { curSettings ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .clip(RoundedCornerShape(16.dp))
                    .background(BeatsColors.Card)
                    .padding(16.dp),
            ) {
                Text("Loudness Leveling", color = Color.White, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                Text("ReplayGain Track / Album or Smart LUFS normalization", color = BeatsColors.TextSecondary, fontSize = 12.sp)
                Spacer(Modifier.height(10.dp))
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    listOf(
                        "Off" to FfiLoudnessMode.OFF,
                        "RG Track" to FfiLoudnessMode.REPLAY_GAIN_TRACK,
                        "RG Album" to FfiLoudnessMode.REPLAY_GAIN_ALBUM,
                        "Smart LUFS" to FfiLoudnessMode.SMART_LUFS,
                    ).forEach { (label, mode) ->
                        FilterChip(
                            selected = curSettings.loudnessMode == mode,
                            onClick = {
                                BeatsCoreHolder.core.updateAudioSettings(curSettings.copy(loudnessMode = mode))
                                BeatsCoreHolder.refreshEqAndSettings()
                            },
                            label = { Text(label, fontSize = 12.sp) },
                            colors = FilterChipDefaults.filterChipColors(
                                selectedContainerColor = BeatsColors.Green,
                                selectedLabelColor = Color.Black,
                            ),
                        )
                    }
                }
            }
        }
    }
}
