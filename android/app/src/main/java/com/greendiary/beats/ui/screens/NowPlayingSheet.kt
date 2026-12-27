package com.greendiary.beats.ui.screens

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsSlimSlider
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.formatDuration
import com.greendiary.beats.ui.components.trackSpecSummary
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiRepeatMode
import uniffi.beats_android_ffi.FfiSleepMode
import uniffi.beats_android_ffi.FfiTrack
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NowPlayingOverlay(
    onClose: () -> Unit,
    onOpenQueue: () -> Unit,
    onOpenEq: () -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val posSec by BeatsCoreHolder.positionSec.collectAsState()
    val lyrics by BeatsCoreHolder.lyrics.collectAsState()
    val ambient by BeatsCoreHolder.ambientColor.collectAsState()
    val eqState by BeatsCoreHolder.eqState.collectAsState()
    val audioSettings by BeatsCoreHolder.audioSettings.collectAsState()
    val track = snapshot.currentTrack ?: return

    val animatedAmbient by animateColorAsState(
        targetValue = ambient,
        animationSpec = tween(420),
        label = "npAmbient",
    )

    var showLyrics by remember { mutableStateOf(false) }
    var showSleepSheet by remember { mutableStateOf(false) }
    val lyricCenter = audioSettings?.lyricsAlignCenter ?: false
    val lyricOffsetSec = audioSettings?.lyricsOffsetSec ?: 0f
    val lyricFontSp = (audioSettings?.lyricsFontSp ?: 22f).coerceIn(14f, 34f)

    var dragging by remember { mutableStateOf(false) }
    var dragSec by remember { mutableFloatStateOf(0f) }
    val displaySec = if (dragging) dragSec.toDouble() else posSec
    val durationSec = snapshot.durationSec.coerceAtLeast(track.durationSec).coerceAtLeast(1.0)

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.NowPlayingBase)
            .background(
                Brush.radialGradient(
                    colorStops = arrayOf(
                        0.0f to animatedAmbient.copy(alpha = 0.78f),
                        0.52f to animatedAmbient.copy(alpha = 0.24f),
                        0.86f to BeatsColors.NowPlayingBase,
                    ),
                    center = Offset(540f, 120f),
                    radius = 1200f,
                )
            )
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(horizontal = 20.dp, vertical = 10.dp),
    ) {
        Column(
            modifier = Modifier.fillMaxSize(),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            // Top bar: collapse chevron, source/album, sleep timer moon
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconButton(onClick = onClose, modifier = Modifier.size(36.dp)) {
                    Icon(
                        imageVector = Icons.Rounded.KeyboardArrowDown,
                        contentDescription = "Collapse",
                        tint = BeatsColors.Chalk,
                        modifier = Modifier.size(26.dp),
                    )
                }
                Column(
                    modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text("Playing from library", color = Color(0xADFFFFFF), fontSize = 11.sp)
                    Text(
                        text = track.album.ifBlank { "Local Library" },
                        color = BeatsColors.Chalk,
                        fontSize = 12.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                val sleepActive = snapshot.sleepMode != FfiSleepMode.Off
                IconButton(onClick = { showSleepSheet = true }, modifier = Modifier.size(36.dp)) {
                    Icon(
                        imageVector = Icons.Rounded.Bedtime,
                        contentDescription = "Sleep timer",
                        tint = if (sleepActive) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }

            // Middle Stage: Artwork OR Synced Lyrics
            if (!showLyrics) {
                Column(
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    verticalArrangement = Arrangement.SpaceEvenly,
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        TrackArtwork(
                            trackId = track.id,
                            size = 280.dp,
                            cornerRadius = 16.dp,
                            modifier = Modifier
                                .fillMaxWidth()
                                .aspectRatio(1f)
                                .shadow(24.dp, RoundedCornerShape(16.dp)),
                        )
                    }

                    Column(modifier = Modifier.fillMaxWidth()) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                                Text(
                                    text = track.title.ifBlank { "Untitled" },
                                    color = BeatsColors.Chalk,
                                    fontSize = 21.sp,
                                    fontWeight = FontWeight.Bold,
                                    letterSpacing = (-0.4).sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = buildString {
                                        append(track.artist.ifBlank { "Unknown Artist" })
                                        if (track.album.isNotBlank()) {
                                            append(" · ")
                                            append(track.album)
                                        }
                                    },
                                    color = Color(0xBDFFFFFF),
                                    fontSize = 13.5.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(top = 2.dp),
                                )
                            }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                IconButton(
                                    onClick = { BeatsCoreHolder.core.toggleFavorite(track.id) },
                                    modifier = Modifier.size(36.dp),
                                ) {
                                    Icon(
                                        imageVector = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                        contentDescription = "Favorite",
                                        tint = if (track.favorite) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                                        modifier = Modifier.size(21.dp),
                                    )
                                }
                                IconButton(
                                    onClick = { onTrackMore(track) },
                                    modifier = Modifier.size(36.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Rounded.MoreVert,
                                        contentDescription = "More",
                                        tint = BeatsColors.ChalkSoft,
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                            }
                        }

                        // Quiet stream-spec pill
                        Box(
                            modifier = Modifier
                                .padding(top = 8.dp)
                                .clip(RoundedCornerShape(6.dp))
                                .background(Color(0x17FFFFFF))
                                .padding(horizontal = 8.dp, vertical = 4.dp),
                        ) {
                            Text(
                                text = trackSpecSummary(track),
                                color = Color(0xD1FFFFFF),
                                fontSize = 10.5.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
            } else {
                // Synced Lyrics Stage
                Column(modifier = Modifier.weight(1f).fillMaxWidth().padding(vertical = 8.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackArtwork(trackId = track.id, size = 38.dp, cornerRadius = 8.dp)
                        Spacer(Modifier.width(10.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = track.title.ifBlank { "Untitled" },
                                color = BeatsColors.Chalk,
                                fontSize = 13.5.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${lyrics?.source ?: "Synced Lyrics"} · Tap any line to seek",
                                color = Color(0xADFFFFFF),
                                fontSize = 11.sp,
                                maxLines = 1,
                            )
                        }
                    }

                    // Offset + Alignment Toolbar
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(BeatsColors.RowDarkBg)
                            .border(1.dp, BeatsColors.Hairline, RoundedCornerShape(10.dp))
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            LyricToolbarBtn("-0.5s") {
                                val next = (lyricOffsetSec - 0.5f).coerceIn(-5f, 5f)
                                BeatsCoreHolder.core.setLyricsOffsetSec(next)
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                            Text(
                                text = String.format(Locale.US, "%+.1fs", lyricOffsetSec),
                                color = BeatsColors.SignalGreen,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                                textAlign = TextAlign.Center,
                                modifier = Modifier
                                    .width(44.dp)
                                    .clickable {
                                        BeatsCoreHolder.core.setLyricsOffsetSec(0f)
                                        BeatsCoreHolder.refreshEqAndSettings()
                                    },
                            )
                            LyricToolbarBtn("+0.5s") {
                                val next = (lyricOffsetSec + 0.5f).coerceIn(-5f, 5f)
                                BeatsCoreHolder.core.setLyricsOffsetSec(next)
                                BeatsCoreHolder.refreshEqAndSettings()
                            }
                        }

                        Row(
                            modifier = Modifier
                                .clip(RoundedCornerShape(7.dp))
                                .background(BeatsColors.TileBg)
                                .padding(2.dp),
                            horizontalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            LyricAlignPill("Left", !lyricCenter) {
                                audioSettings?.let { cur ->
                                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(lyricsAlignCenter = false))
                                    BeatsCoreHolder.refreshEqAndSettings()
                                }
                            }
                            LyricAlignPill("Center", lyricCenter) {
                                audioSettings?.let { cur ->
                                    BeatsCoreHolder.core.updateAudioSettings(cur.copy(lyricsAlignCenter = true))
                                    BeatsCoreHolder.refreshEqAndSettings()
                                }
                            }
                        }
                    }

                    Spacer(Modifier.height(10.dp))

                    val lyr = lyrics
                    val syncedLines = lyr?.synced.orEmpty()
                    val plainText = lyr?.plain.orEmpty().trim()
                    if (syncedLines.isEmpty() && plainText.isEmpty()) {
                        Box(modifier = Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                            Text(
                                text = "No lyrics found for this track yet.",
                                color = Color(0x88FFFFFF),
                                fontSize = 14.sp,
                                textAlign = TextAlign.Center,
                            )
                        }
                    } else if (syncedLines.isNotEmpty()) {
                        val effectiveSec = displaySec + lyricOffsetSec
                        val activeIdx = remember(syncedLines, effectiveSec) {
                            var found = -1
                            for (i in syncedLines.indices) {
                                if (effectiveSec >= syncedLines[i].timeSec) found = i
                            }
                            found
                        }
                        val listState = rememberLazyListState()
                        LaunchedEffect(activeIdx) {
                            if (activeIdx >= 0) {
                                listState.animateScrollToItem((activeIdx - 2).coerceAtLeast(0))
                            }
                        }
                        LazyColumn(
                            state = listState,
                            modifier = Modifier.weight(1f).fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(15.dp),
                        ) {
                            itemsIndexed(syncedLines) { idx, line ->
                                val isActive = idx == activeIdx
                                val isPast = activeIdx >= 0 && idx < activeIdx
                                val baseSp = lyricFontSp
                                Text(
                                    text = line.text,
                                    color = when {
                                        isActive -> BeatsColors.Chalk
                                        isPast -> Color(0x7AFFFFFF)
                                        else -> Color(0x57FFFFFF)
                                    },
                                    fontSize = (if (isActive) baseSp else (baseSp - 3f).coerceAtLeast(13f)).sp,
                                    fontWeight = FontWeight.Bold,
                                    lineHeight = (if (isActive) baseSp + 7f else baseSp + 3f).sp,
                                    textAlign = if (lyricCenter) TextAlign.Center else TextAlign.Start,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable {
                                            BeatsCoreHolder.core.seekSec(line.timeSec)
                                        },
                                )
                            }
                        }
                    } else {
                        val plainLines = remember(plainText) { plainText.lines() }
                        LazyColumn(
                            modifier = Modifier.weight(1f).fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            itemsIndexed(plainLines) { _, line ->
                                Text(
                                    text = line,
                                    color = BeatsColors.ChalkSoft,
                                    fontSize = (lyricFontSp - 2f).coerceAtLeast(14f).sp,
                                    fontWeight = FontWeight.Medium,
                                    lineHeight = (lyricFontSp + 5f).sp,
                                    textAlign = if (lyricCenter) TextAlign.Center else TextAlign.Start,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        }
                    }
                }
            }

            // Bottom Controls Block (Scrubber, Transport, Mode Bar)
            Column(modifier = Modifier.fillMaxWidth()) {
                BeatsSlimSlider(
                    value = displaySec.toFloat().coerceIn(0f, durationSec.toFloat()),
                    valueRange = 0f..durationSec.toFloat(),
                    onValueChange = {
                        dragging = true
                        dragSec = it
                    },
                    onValueChangeFinished = {
                        BeatsCoreHolder.core.seekSec(dragSec.toDouble())
                        dragging = false
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(formatDuration(displaySec), color = Color(0xADFFFFFF), fontSize = 11.sp)
                    Text(formatDuration(durationSec), color = Color(0xADFFFFFF), fontSize = 11.sp)
                }

                // 5-button Transport Row
                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    IconButton(onClick = { BeatsCoreHolder.core.setShuffle(!snapshot.shuffle) }) {
                        Icon(
                            imageVector = Icons.Rounded.Shuffle,
                            contentDescription = "Shuffle",
                            tint = if (snapshot.shuffle) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                            modifier = Modifier.size(21.dp),
                        )
                    }
                    IconButton(onClick = { BeatsCoreHolder.core.prevTrack() }) {
                        Icon(
                            imageVector = Icons.Rounded.SkipPrevious,
                            contentDescription = "Previous",
                            tint = BeatsColors.Chalk,
                            modifier = Modifier.size(30.dp),
                        )
                    }
                    Box(
                        modifier = Modifier
                            .size(58.dp)
                            .shadow(12.dp, CircleShape)
                            .clip(CircleShape)
                            .background(BeatsColors.Chalk)
                            .clickable { BeatsCoreHolder.togglePlayPause() },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = if (snapshot.isPlaying) "Pause" else "Play",
                            tint = BeatsColors.VoidBlack,
                            modifier = Modifier.size(30.dp),
                        )
                    }
                    IconButton(onClick = { BeatsCoreHolder.core.nextTrack() }) {
                        Icon(
                            imageVector = Icons.Rounded.SkipNext,
                            contentDescription = "Next",
                            tint = BeatsColors.Chalk,
                            modifier = Modifier.size(30.dp),
                        )
                    }
                    IconButton(
                        onClick = {
                            val nextMode = when (snapshot.repeat) {
                                FfiRepeatMode.OFF -> FfiRepeatMode.ALL
                                FfiRepeatMode.ALL -> FfiRepeatMode.ONE
                                FfiRepeatMode.ONE -> FfiRepeatMode.OFF
                            }
                            BeatsCoreHolder.core.setRepeat(nextMode)
                        },
                    ) {
                        Icon(
                            imageVector = if (snapshot.repeat == FfiRepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                            contentDescription = "Repeat",
                            tint = if (snapshot.repeat != FfiRepeatMode.OFF) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                            modifier = Modifier.size(21.dp),
                        )
                    }
                }

                HorizontalDivider(color = BeatsColors.Hairline)

                // Bottom Bar: EQ icon | Artwork / Lyrics Segmented Pill | Queue icon
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    IconButton(onClick = onOpenEq, modifier = Modifier.size(36.dp)) {
                        Icon(
                            imageVector = Icons.Rounded.Equalizer,
                            contentDescription = "10-Band EQ",
                            tint = if (eqState?.enabled == true) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                            modifier = Modifier.size(20.dp),
                        )
                    }

                    Row(
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .background(BeatsColors.RowDarkBg)
                            .padding(3.dp),
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        ModeSwitchPill("Artwork", !showLyrics) { showLyrics = false }
                        ModeSwitchPill("Lyrics", showLyrics) { showLyrics = true }
                    }

                    IconButton(onClick = onOpenQueue, modifier = Modifier.size(36.dp)) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.QueueMusic,
                            contentDescription = "Live Queue",
                            tint = BeatsColors.ChalkSoft,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }
        }
    }

    if (showSleepSheet) {
        ModalBottomSheet(
            onDismissRequest = { showSleepSheet = false },
            containerColor = BeatsColors.SheetBg,
            contentColor = BeatsColors.Chalk,
            shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .padding(bottom = 26.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = "Sleep timer",
                    color = BeatsColors.Chalk,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(bottom = 6.dp),
                )
                val options = listOf(
                    0 to "Off",
                    -1 to "End of current track",
                    15 to "Stop playback in 15 minutes",
                    30 to "Stop playback in 30 minutes",
                    45 to "Stop playback in 45 minutes",
                    60 to "Stop playback in 60 minutes",
                )
                options.forEach { (mins, label) ->
                    val active = when (val m = snapshot.sleepMode) {
                        FfiSleepMode.Off -> mins == 0
                        FfiSleepMode.EndOfTrack -> mins == -1
                        is FfiSleepMode.Minutes -> m.mins.toInt() == mins
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(if (active) BeatsColors.SignalGreenSoft else Color.Transparent)
                            .clickable {
                                BeatsCoreHolder.core.setSleepTimer(
                                    when (mins) {
                                        0 -> FfiSleepMode.Off
                                        -1 -> FfiSleepMode.EndOfTrack
                                        else -> FfiSleepMode.Minutes(mins.toUInt())
                                    }
                                )
                                showSleepSheet = false
                            }
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = label,
                            color = if (active) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                            fontSize = 13.sp,
                            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                        )
                        if (active) {
                            Text("Active", color = BeatsColors.SignalGreen, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ModeSwitchPill(label: String, selected: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(if (selected) BeatsColors.Chalk else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 6.dp),
    ) {
        Text(
            text = label,
            color = if (selected) BeatsColors.VoidBlack else Color(0xB8FFFFFF),
            fontSize = 11.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
private fun LyricToolbarBtn(label: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(BeatsColors.PillInactive)
            .clickable(onClick = onClick)
            .padding(horizontal = 7.dp, vertical = 3.dp),
    ) {
        Text(label, color = BeatsColors.ChalkSoft, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun LyricAlignPill(label: String, selected: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(5.dp))
            .background(if (selected) BeatsColors.Chalk else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 3.dp),
    ) {
        Text(
            text = label,
            color = if (selected) BeatsColors.VoidBlack else BeatsColors.Ash,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}
