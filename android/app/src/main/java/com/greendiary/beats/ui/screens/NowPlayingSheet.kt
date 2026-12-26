package com.greendiary.beats.ui.screens

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.FormatAlignLeft
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.FormatAlignCenter
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.QualityBadge
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.formatDuration
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiRepeatMode
import uniffi.beats_android_ffi.FfiSleepMode
import java.util.Locale

@Composable
fun NowPlayingOverlay(
    onClose: () -> Unit,
    onOpenQueue: () -> Unit,
    onOpenEq: () -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val posSec by BeatsCoreHolder.positionSec.collectAsState()
    val lyrics by BeatsCoreHolder.lyrics.collectAsState()
    val settings by BeatsCoreHolder.audioSettings.collectAsState()
    val rawAmbient by BeatsCoreHolder.ambientColor.collectAsState()
    val ambient by animateColorAsState(
        targetValue = rawAmbient,
        animationSpec = tween(durationMillis = 700),
        label = "ambientGlow",
    )

    val track = snapshot.currentTrack ?: return
    var showLyrics by remember { mutableStateOf(false) }
    var showSleepDialog by remember { mutableStateOf(false) }
    var dragging by remember { mutableStateOf(false) }
    var dragFraction by remember { mutableFloatStateOf(0f) }

    val duration = snapshot.durationSec.coerceAtLeast(0.01)
    val sliderVal = if (dragging) dragFraction else (posSec / duration).toFloat().coerceIn(0f, 1f)
    val offsetSec = settings?.lyricsOffsetSec ?: 0f
    val fontSp = settings?.lyricsFontSp ?: 22f
    val alignCenter = settings?.lyricsAlignCenter ?: false

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(
                Brush.verticalGradient(
                    colors = listOf(
                        ambient.copy(alpha = 0.42f),
                        Color(0xFF0A0A0A),
                        BeatsColors.Canvas,
                    )
                )
            )
            .statusBarsPadding()
            .navigationBarsPadding(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 22.dp, vertical = 8.dp),
        ) {
            // Top bar
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconButton(onClick = onClose) {
                    Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = "Close", tint = Color.White, modifier = Modifier.size(30.dp))
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("NOW PLAYING", color = BeatsColors.TextSecondary, fontSize = 10.sp, letterSpacing = 1.4.sp, fontWeight = FontWeight.Bold)
                    Text(
                        text = track.album.ifBlank { "Local Library" },
                        color = BeatsColors.TextPrimary,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                IconButton(onClick = { showSleepDialog = true }) {
                    Icon(
                        Icons.Rounded.Bedtime,
                        contentDescription = "Sleep Timer",
                        tint = if (snapshot.sleepMode != FfiSleepMode.Off) BeatsColors.Green else Color.White,
                    )
                }
            }

            Spacer(Modifier.height(10.dp))

            // Center: Artwork OR Synced Lyrics
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                contentAlignment = Alignment.Center,
            ) {
                if (!showLyrics) {
                    TrackArtwork(
                        trackId = track.id,
                        size = 320.dp,
                        cornerRadius = 18.dp,
                        modifier = Modifier
                            .fillMaxWidth(0.9f)
                            .aspectRatio(1f),
                    )
                } else {
                    val lyr = lyrics
                    Column(modifier = Modifier.fillMaxSize()) {
                        // Live Lyrics offset + alignment + font controls
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(bottom = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            FilterChip(
                                selected = false,
                                onClick = {
                                    val next = (offsetSec - 0.5f).coerceIn(-5f, 5f)
                                    BeatsCoreHolder.core.setLyricsOffsetSec(next)
                                    BeatsCoreHolder.refreshEqAndSettings()
                                },
                                label = { Text("-0.5s", fontSize = 11.sp) },
                            )
                            Text(
                                text = String.format(Locale.US, "%+.1fs", offsetSec),
                                color = if (offsetSec != 0f) BeatsColors.Green else BeatsColors.TextSecondary,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            FilterChip(
                                selected = false,
                                onClick = {
                                    val next = (offsetSec + 0.5f).coerceIn(-5f, 5f)
                                    BeatsCoreHolder.core.setLyricsOffsetSec(next)
                                    BeatsCoreHolder.refreshEqAndSettings()
                                },
                                label = { Text("+0.5s", fontSize = 11.sp) },
                            )
                            Spacer(Modifier.weight(1f))
                            IconButton(
                                onClick = {
                                    settings?.let { cur ->
                                        BeatsCoreHolder.core.updateAudioSettings(
                                            cur.copy(lyricsAlignCenter = !cur.lyricsAlignCenter)
                                        )
                                        BeatsCoreHolder.refreshEqAndSettings()
                                    }
                                },
                                modifier = Modifier.size(34.dp),
                            ) {
                                Icon(
                                    imageVector = if (alignCenter) Icons.Rounded.FormatAlignCenter else Icons.AutoMirrored.Rounded.FormatAlignLeft,
                                    contentDescription = "Lyrics Alignment",
                                    tint = Color.White,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                            FilterChip(
                                selected = false,
                                onClick = {
                                    settings?.let { cur ->
                                        val nextSp = if (cur.lyricsFontSp >= 26f) 18f else cur.lyricsFontSp + 4f
                                        BeatsCoreHolder.core.updateAudioSettings(cur.copy(lyricsFontSp = nextSp))
                                        BeatsCoreHolder.refreshEqAndSettings()
                                    }
                                },
                                label = { Text("${fontSp.toInt()}sp", fontSize = 11.sp) },
                            )
                        }

                        if (lyr == null) {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                Text("No lyrics found for this track", color = BeatsColors.TextSecondary, fontSize = 15.sp)
                            }
                        } else if (lyr.synced.isNotEmpty()) {
                            val adjustedPos = posSec + offsetSec
                            val activeIdx = remember(adjustedPos, lyr) {
                                lyr.synced.indexOfLast { it.timeSec <= adjustedPos }.coerceAtLeast(0)
                            }
                            val listState = rememberLazyListState()
                            LaunchedEffect(activeIdx) {
                                listState.animateScrollToItem((activeIdx - 2).coerceAtLeast(0))
                            }
                            LazyColumn(
                                state = listState,
                                contentPadding = PaddingValues(vertical = 24.dp),
                                verticalArrangement = Arrangement.spacedBy(14.dp),
                                modifier = Modifier.fillMaxSize(),
                            ) {
                                itemsIndexed(lyr.synced) { idx, line ->
                                    val active = idx == activeIdx
                                    Text(
                                        text = line.text.ifBlank { "♪" },
                                        color = if (active) Color.White else BeatsColors.TextSecondary.copy(alpha = 0.55f),
                                        fontSize = fontSp.sp,
                                        lineHeight = (fontSp * 1.35f).sp,
                                        fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                                        textAlign = if (alignCenter) TextAlign.Center else TextAlign.Start,
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .clip(RoundedCornerShape(8.dp))
                                            .clickable {
                                                BeatsCoreHolder.core.seekSec((line.timeSec - offsetSec).coerceAtLeast(0.0))
                                            }
                                            .padding(vertical = 2.dp),
                                    )
                                }
                            }
                        } else {
                            LazyColumn(contentPadding = PaddingValues(vertical = 16.dp), modifier = Modifier.fillMaxSize()) {
                                item {
                                    Text(
                                        text = lyr.plain,
                                        color = BeatsColors.TextPrimary,
                                        fontSize = fontSp.sp,
                                        lineHeight = (fontSp * 1.4f).sp,
                                        textAlign = if (alignCenter) TextAlign.Center else TextAlign.Start,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                }
                            }
                        }
                    }
                }
            }

            Spacer(Modifier.height(12.dp))

            // Track Title + Favorite + Spec Line
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = track.title.ifBlank { "Untitled" },
                        color = Color.White,
                        fontSize = 21.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = track.artist.ifBlank { "Unknown Artist" },
                        color = BeatsColors.TextSecondary,
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(5.dp))
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        QualityBadge(track.qualityBadge, track.isHires, track.lossless)
                        Text(track.specLine, color = BeatsColors.TextTertiary, fontSize = 11.sp, maxLines = 1)
                    }
                }
                IconButton(onClick = { BeatsCoreHolder.core.toggleFavorite(track.id) }) {
                    Icon(
                        imageVector = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = "Favorite",
                        tint = if (track.favorite) BeatsColors.Green else Color.White,
                        modifier = Modifier.size(28.dp),
                    )
                }
            }

            Spacer(Modifier.height(8.dp))

            // Seekbar
            Slider(
                value = sliderVal,
                onValueChange = {
                    dragging = true
                    dragFraction = it
                },
                onValueChangeFinished = {
                    BeatsCoreHolder.core.seekSec(dragFraction * duration)
                    dragging = false
                },
                colors = SliderDefaults.colors(
                    thumbColor = Color.White,
                    activeTrackColor = BeatsColors.Green,
                    inactiveTrackColor = BeatsColors.Hairline,
                ),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(formatDuration(sliderVal * duration), color = BeatsColors.TextSecondary, fontSize = 11.sp)
                Text(formatDuration(duration), color = BeatsColors.TextSecondary, fontSize = 11.sp)
            }

            Spacer(Modifier.height(8.dp))

            // Transport Controls
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconButton(onClick = { BeatsCoreHolder.core.setShuffle(!snapshot.shuffle) }) {
                    Icon(
                        Icons.Rounded.Shuffle,
                        contentDescription = "Shuffle",
                        tint = if (snapshot.shuffle) BeatsColors.Green else BeatsColors.TextSecondary,
                    )
                }
                IconButton(onClick = { BeatsCoreHolder.core.prevTrack() }, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Rounded.SkipPrevious, contentDescription = "Previous", tint = Color.White, modifier = Modifier.size(36.dp))
                }
                Box(
                    modifier = Modifier
                        .size(66.dp)
                        .clip(CircleShape)
                        .background(Color.White)
                        .clickable { BeatsCoreHolder.togglePlayPause() },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = "Play/Pause",
                        tint = Color.Black,
                        modifier = Modifier.size(38.dp),
                    )
                }
                IconButton(onClick = { BeatsCoreHolder.core.nextTrack() }, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Rounded.SkipNext, contentDescription = "Next", tint = Color.White, modifier = Modifier.size(36.dp))
                }
                IconButton(
                    onClick = {
                        val next = when (snapshot.repeat) {
                            FfiRepeatMode.OFF -> FfiRepeatMode.ALL
                            FfiRepeatMode.ALL -> FfiRepeatMode.ONE
                            FfiRepeatMode.ONE -> FfiRepeatMode.OFF
                        }
                        BeatsCoreHolder.core.setRepeat(next)
                    }
                ) {
                    Icon(
                        imageVector = if (snapshot.repeat == FfiRepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        contentDescription = "Repeat",
                        tint = if (snapshot.repeat != FfiRepeatMode.OFF) BeatsColors.Green else BeatsColors.TextSecondary,
                    )
                }
            }

            Spacer(Modifier.height(10.dp))

            // Bottom utility row: Lyrics toggle, EQ, Queue
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
            ) {
                FilterChip(
                    selected = showLyrics,
                    onClick = { showLyrics = !showLyrics },
                    leadingIcon = { Icon(Icons.Rounded.Lyrics, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    label = { Text("Lyrics") },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = BeatsColors.Green.copy(alpha = 0.2f),
                        selectedLabelColor = BeatsColors.Green,
                        selectedLeadingIconColor = BeatsColors.Green,
                    ),
                )
                FilterChip(
                    selected = false,
                    onClick = {
                        onClose()
                        onOpenEq()
                    },
                    leadingIcon = { Icon(Icons.Rounded.Equalizer, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    label = { Text("EQ") },
                )
                FilterChip(
                    selected = false,
                    onClick = onOpenQueue,
                    leadingIcon = { Icon(Icons.AutoMirrored.Rounded.QueueMusic, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    label = { Text("Queue (${snapshot.queueLen})") },
                )
            }
        }
    }

    if (showSleepDialog) {
        AlertDialog(
            onDismissRequest = { showSleepDialog = false },
            containerColor = BeatsColors.Surface,
            title = { Text("Sleep Timer", color = Color.White) },
            text = {
                Column {
                    val options = listOf(
                        "Off" to FfiSleepMode.Off,
                        "15 minutes" to FfiSleepMode.Minutes(15u),
                        "30 minutes" to FfiSleepMode.Minutes(30u),
                        "45 minutes" to FfiSleepMode.Minutes(45u),
                        "60 minutes" to FfiSleepMode.Minutes(60u),
                        "End of current track" to FfiSleepMode.EndOfTrack,
                    )
                    options.forEach { (label, mode) ->
                        Text(
                            text = label,
                            color = if (snapshot.sleepMode == mode) BeatsColors.Green else Color.White,
                            fontWeight = if (snapshot.sleepMode == mode) FontWeight.Bold else FontWeight.Normal,
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable {
                                    BeatsCoreHolder.core.setSleepTimer(mode)
                                    showSleepDialog = false
                                }
                                .padding(vertical = 11.dp),
                        )
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showSleepDialog = false }) {
                    Text("Close", color = BeatsColors.Green)
                }
            },
        )
    }
}
