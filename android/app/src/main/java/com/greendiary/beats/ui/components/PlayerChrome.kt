package com.greendiary.beats.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiPlaybackSnapshot
import java.util.Locale

/**
 * Full-width borderless Mini-Player with interactive seamless seek bar along the top edge,
 * ambient gradient wash, 44dp cover, title + artist · badge, heart + play/pause.
 */
@Composable
fun MiniPlayerBar(
    snapshot: FfiPlaybackSnapshot,
    positionSec: Double,
    ambientColor: Color,
    onOpenNowPlaying: () -> Unit,
    onTogglePlay: () -> Unit,
    onToggleFavorite: (Long) -> Unit,
) {
    val track = snapshot.currentTrack ?: return
    val duration = snapshot.durationSec.coerceAtLeast(0.0)
    var barWidthPx by remember { mutableFloatStateOf(1f) }
    var scrubFrac by remember(track.id) { mutableFloatStateOf(0f) }
    var scrubbing by remember(track.id) { mutableStateOf(false) }

    val progress = if (scrubbing) {
        scrubFrac
    } else if (duration > 0.0) {
        (positionSec / duration).toFloat().coerceIn(0f, 1f)
    } else 0f

    val animatedAmbient by animateColorAsState(
        targetValue = ambientColor,
        animationSpec = tween(360),
        label = "miniAmbient",
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(BeatsColors.VoidBlack)
            .background(
                Brush.horizontalGradient(
                    colorStops = arrayOf(
                        0.0f to animatedAmbient.copy(alpha = 0.42f),
                        0.72f to Color(0xFA161616),
                        1.0f to Color(0xFA161616),
                    )
                )
            )
            .clickable(onClick = onOpenNowPlaying),
    ) {
        // Interactive top progress hairline (seamless seek by tap or drag)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(6.dp)
                .onSizeChanged { barWidthPx = it.width.toFloat().coerceAtLeast(1f) }
                .pointerInput(track.id, duration) {
                    if (duration <= 0.0) return@pointerInput
                    detectTapGestures { offset ->
                        val f = (offset.x / barWidthPx).coerceIn(0f, 1f)
                        BeatsCoreHolder.seekSec(f * duration)
                    }
                }
                .pointerInput(track.id, duration) {
                    if (duration <= 0.0) return@pointerInput
                    detectHorizontalDragGestures(
                        onDragStart = { offset ->
                            scrubbing = true
                            scrubFrac = (offset.x / barWidthPx).coerceIn(0f, 1f)
                        },
                        onDragEnd = {
                            BeatsCoreHolder.seekSec(scrubFrac * duration)
                            scrubbing = false
                        },
                        onDragCancel = { scrubbing = false },
                        onHorizontalDrag = { change, _ ->
                            change.consume()
                            scrubFrac = (change.position.x / barWidthPx).coerceIn(0f, 1f)
                        },
                    )
                },
            contentAlignment = Alignment.TopStart,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(if (scrubbing) 4.dp else 2.5.dp)
                    .background(Color(0x28FFFFFF)),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth(progress)
                        .height(if (scrubbing) 4.dp else 2.5.dp)
                        .background(BeatsColors.Chalk),
                )
            }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TrackArtwork(trackId = track.id, size = 44.dp, cornerRadius = 8.dp)
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = track.title.ifBlank { "Untitled" },
                    color = BeatsColors.Chalk,
                    fontSize = 14.5.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val badge = track.qualityBadge?.takeIf { it.isNotBlank() } ?: track.codec
                val sub = buildString {
                    append(track.artist.ifBlank { "Unknown Artist" })
                    if (badge.isNotBlank()) {
                        append(" · ")
                        append(badge.uppercase(Locale.US))
                    }
                }
                Text(
                    text = sub,
                    color = BeatsColors.Ash,
                    fontSize = 12.5.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            IconButton(
                onClick = { onToggleFavorite(track.id) },
                modifier = Modifier.size(38.dp),
            ) {
                Icon(
                    imageVector = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    contentDescription = "Favorite",
                    tint = if (track.favorite) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                    modifier = Modifier.size(21.dp),
                )
            }
            Spacer(Modifier.width(2.dp))
            IconButton(
                onClick = onTogglePlay,
                modifier = Modifier.size(38.dp),
            ) {
                Icon(
                    imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    contentDescription = if (snapshot.isPlaying) "Pause" else "Play",
                    tint = BeatsColors.Chalk,
                    modifier = Modifier.size(26.dp),
                )
            }
        }
    }
}

enum class BeatsRootTab(val label: String, val icon: ImageVector) {
    Home("Home", Icons.Rounded.Home),
    Library("Library", Icons.Rounded.LibraryMusic),
    Search("Search", Icons.Rounded.Search),
    Settings("Settings", Icons.Rounded.Settings),
}

/**
 * 4-destination Liquid Glass bottom navigation bar:
 * Active destination glows inside a translucent frosted liquid-glass capsule with luminous specular rim.
 */
@Composable
fun BeatsBottomNav(
    activeTab: BeatsRootTab,
    onSelectTab: (BeatsRootTab) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(
                Brush.verticalGradient(
                    colors = listOf(Color(0xF50B0B0D), BeatsColors.VoidBlack)
                )
            )
            .navigationBarsPadding()
            .height(68.dp)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        BeatsRootTab.entries.forEach { tab ->
            val selected = tab == activeTab
            val interactionSource = remember { MutableInteractionSource() }
            val capsuleShape = RoundedCornerShape(999.dp)

            val pillModifier = if (selected) {
                Modifier
                    .weight(1f)
                    .clip(capsuleShape)
                    .background(
                        Brush.verticalGradient(
                            colorStops = arrayOf(
                                0.0f to Color(0x36FFFFFF),
                                0.48f to Color(0x18FFFFFF),
                                1.0f to Color(0x24FFFFFF),
                            )
                        )
                    )
                    .border(
                        width = 1.dp,
                        brush = Brush.verticalGradient(
                            colorStops = arrayOf(
                                0.0f to Color(0x66FFFFFF),
                                0.55f to Color(0x1CFFFFFF),
                                1.0f to Color(0x3DFFFFFF),
                            )
                        ),
                        shape = capsuleShape,
                    )
            } else {
                Modifier
                    .weight(1f)
                    .clip(capsuleShape)
            }

            Column(
                modifier = pillModifier
                    .clickable(
                        interactionSource = interactionSource,
                        indication = null,
                        onClick = { onSelectTab(tab) },
                    )
                    .padding(vertical = 6.dp, horizontal = 4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Icon(
                    imageVector = tab.icon,
                    contentDescription = tab.label,
                    tint = if (selected) BeatsColors.Chalk else BeatsColors.Ash,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    text = tab.label,
                    color = if (selected) BeatsColors.Chalk else BeatsColors.Ash,
                    fontSize = 11.5.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                )
            }
        }
    }
}
