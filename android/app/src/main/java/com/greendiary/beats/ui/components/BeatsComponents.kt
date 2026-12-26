package com.greendiary.beats.ui.components

import android.graphics.Bitmap
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiPlaybackSnapshot
import uniffi.beats_android_ffi.FfiPlaylist
import uniffi.beats_android_ffi.FfiTrack
import java.util.Locale

fun formatDuration(sec: Double): String {
    val total = sec.toLong().coerceAtLeast(0L)
    val mins = total / 60L
    val rem = total % 60L
    return String.format(Locale.US, "%d:%02d", mins, rem)
}

@Composable
fun TrackArtwork(
    trackId: Long?,
    size: Dp,
    cornerRadius: Dp = 8.dp,
    modifier: Modifier = Modifier,
) {
    var bitmap by remember(trackId) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(trackId) {
        bitmap = if (trackId != null) BeatsCoreHolder.loadCoverBitmap(trackId) else null
    }
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(cornerRadius))
            .background(BeatsColors.Card),
        contentAlignment = Alignment.Center,
    ) {
        val bmp = bitmap
        if (bmp != null) {
            Image(
                bitmap = bmp.asImageBitmap(),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Icon(
                imageVector = Icons.Rounded.Album,
                contentDescription = null,
                tint = BeatsColors.TextTertiary,
                modifier = Modifier.size(size * 0.45f),
            )
        }
    }
}

@Composable
fun QualityBadge(badge: String, isHiRes: Boolean, lossless: Boolean) {
    val accent = when {
        isHiRes -> BeatsColors.HiResGold
        lossless -> BeatsColors.Green
        else -> BeatsColors.TextSecondary
    }
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(4.dp))
            .background(accent.copy(alpha = 0.14f))
            .border(0.75.dp, accent.copy(alpha = 0.45f), RoundedCornerShape(4.dp))
            .padding(horizontal = 5.dp, vertical = 1.dp),
    ) {
        Text(
            text = badge,
            color = accent,
            fontSize = 9.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
        )
    }
}

@Composable
fun PlayingBarsIndicator(isPlaying: Boolean, modifier: Modifier = Modifier) {
    val inf = rememberInfiniteTransition(label = "bars")
    val b1 by inf.animateFloat(
        initialValue = 0.25f,
        targetValue = 1.0f,
        animationSpec = infiniteRepeatable(tween(420, easing = LinearEasing), RepeatMode.Reverse),
        label = "b1",
    )
    val b2 by inf.animateFloat(
        initialValue = 0.9f,
        targetValue = 0.2f,
        animationSpec = infiniteRepeatable(tween(340, easing = LinearEasing), RepeatMode.Reverse),
        label = "b2",
    )
    val b3 by inf.animateFloat(
        initialValue = 0.35f,
        targetValue = 0.95f,
        animationSpec = infiniteRepeatable(tween(510, easing = LinearEasing), RepeatMode.Reverse),
        label = "b3",
    )
    val heights = if (isPlaying) listOf(b1, b2, b3) else listOf(0.3f, 0.55f, 0.35f)
    Row(
        modifier = modifier.height(14.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        heights.forEach { frac ->
            Box(
                modifier = Modifier
                    .width(2.5.dp)
                    .height(14.dp * frac)
                    .clip(RoundedCornerShape(1.dp))
                    .background(BeatsColors.Green)
            )
        }
    }
}

@Composable
fun TrackRow(
    track: FfiTrack,
    isCurrent: Boolean,
    isPlaying: Boolean,
    onClick: () -> Unit,
    onMoreClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TrackArtwork(trackId = track.id, size = 48.dp, cornerRadius = 8.dp)
        Spacer(Modifier.width(12.dp))
        Column(modifier = Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (isCurrent) {
                    PlayingBarsIndicator(isPlaying = isPlaying)
                    Spacer(Modifier.width(6.dp))
                }
                Text(
                    text = track.title.ifBlank { "Untitled" },
                    color = if (isCurrent) BeatsColors.Green else BeatsColors.TextPrimary,
                    fontSize = 15.sp,
                    fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.height(2.dp))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (track.isHires || track.lossless) {
                    QualityBadge(track.qualityBadge, track.isHires, track.lossless)
                }
                Text(
                    text = "${track.artist.ifBlank { "Unknown Artist" }} · ${formatDuration(track.durationSec)}",
                    color = BeatsColors.TextSecondary,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        IconButton(onClick = onMoreClick) {
            Icon(
                imageVector = Icons.Rounded.MoreVert,
                contentDescription = "Track options",
                tint = BeatsColors.TextSecondary,
            )
        }
    }
}

@Composable
fun MiniPlayerBar(
    snapshot: FfiPlaybackSnapshot,
    positionSec: Double,
    onOpenNowPlaying: () -> Unit,
    onTogglePlay: () -> Unit,
    onToggleFavorite: (Long) -> Unit,
) {
    val track = snapshot.currentTrack ?: return
    val progress = if (snapshot.durationSec > 0.0) {
        (positionSec / snapshot.durationSec).toFloat().coerceIn(0f, 1f)
    } else 0f

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 10.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(BeatsColors.Card)
            .border(0.75.dp, BeatsColors.Hairline, RoundedCornerShape(14.dp))
            .clickable(onClick = onOpenNowPlaying),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TrackArtwork(trackId = track.id, size = 42.dp, cornerRadius = 8.dp)
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = track.title.ifBlank { "Untitled" },
                    color = BeatsColors.TextPrimary,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = track.artist.ifBlank { "Unknown Artist" },
                    color = BeatsColors.TextSecondary,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            IconButton(onClick = { onToggleFavorite(track.id) }) {
                Icon(
                    imageVector = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    contentDescription = "Favorite",
                    tint = if (track.favorite) BeatsColors.Green else BeatsColors.TextSecondary,
                )
            }
            IconButton(onClick = onTogglePlay) {
                Icon(
                    imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    contentDescription = "Play/Pause",
                    tint = BeatsColors.TextPrimary,
                    modifier = Modifier.size(28.dp),
                )
            }
        }
        LinearProgressIndicator(
            progress = { progress },
            modifier = Modifier
                .fillMaxWidth()
                .height(2.5.dp),
            color = BeatsColors.Green,
            trackColor = BeatsColors.Hairline,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackActionSheet(
    track: FfiTrack,
    playlists: List<FfiPlaylist>,
    onDismiss: () -> Unit,
    onPlayNext: () -> Unit,
    onAddToQueue: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: (Long) -> Unit,
) {
    var pickingPlaylist by remember { mutableStateOf(false) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = BeatsColors.Surface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(bottom = 28.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TrackArtwork(trackId = track.id, size = 48.dp, cornerRadius = 8.dp)
                Spacer(Modifier.width(12.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = track.title,
                        color = BeatsColors.TextPrimary,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = "${track.artist} · ${track.album}",
                        color = BeatsColors.TextSecondary,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(3.dp))
                    Text(
                        text = track.specLine,
                        color = BeatsColors.Green,
                        fontSize = 11.sp,
                        maxLines = 1,
                    )
                }
            }
            HorizontalDivider(color = BeatsColors.Hairline, modifier = Modifier.padding(vertical = 8.dp))

            if (!pickingPlaylist) {
                SheetActionRow(Icons.Rounded.SkipNext, "Play Next") {
                    onPlayNext()
                    onDismiss()
                }
                SheetActionRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to Queue") {
                    onAddToQueue()
                    onDismiss()
                }
                SheetActionRow(
                    if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    if (track.favorite) "Remove from Favorites" else "Add to Favorites",
                    tint = if (track.favorite) BeatsColors.Green else BeatsColors.TextPrimary,
                ) {
                    onToggleFavorite()
                    onDismiss()
                }
                SheetActionRow(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to Playlist") {
                    pickingPlaylist = true
                }
                SheetActionRow(Icons.Rounded.Info, "File: ${track.path.substringAfterLast('/')}", tint = BeatsColors.TextSecondary) {}
            } else {
                Text(
                    text = "Choose Playlist",
                    color = BeatsColors.TextSecondary,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp),
                )
                if (playlists.isEmpty()) {
                    Text(
                        text = "No playlists yet — create one in Library → Playlists.",
                        color = BeatsColors.TextTertiary,
                        fontSize = 13.sp,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
                    )
                } else {
                    playlists.forEach { pl ->
                        SheetActionRow(Icons.AutoMirrored.Rounded.PlaylistAdd, "${pl.name} (${pl.trackCount})") {
                            onAddToPlaylist(pl.id)
                            onDismiss()
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SheetActionRow(
    icon: ImageVector,
    label: String,
    tint: Color = BeatsColors.TextPrimary,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(imageVector = icon, contentDescription = null, tint = tint, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(16.dp))
        Text(text = label, color = tint, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
