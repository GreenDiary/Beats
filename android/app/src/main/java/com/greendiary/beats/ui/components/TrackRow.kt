package com.greendiary.beats.ui.components

import android.graphics.Bitmap
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiTrack
import java.util.Locale

@Composable
fun TrackArtwork(
    trackId: Long?,
    size: Dp,
    cornerRadius: Dp = 8.dp,
    circle: Boolean = false,
    modifier: Modifier = Modifier,
) {
    val artVer by BeatsCoreHolder.artVersion.collectAsState()
    var bitmap by remember(trackId) {
        mutableStateOf(trackId?.let { BeatsCoreHolder.getCachedCoverBitmap(it) })
    }
    LaunchedEffect(trackId, artVer) {
        if (trackId == null) {
            bitmap = null
        } else {
            val cached = BeatsCoreHolder.getCachedCoverBitmap(trackId)
            if (cached != null) {
                bitmap = cached
            } else {
                bitmap = BeatsCoreHolder.loadCoverBitmap(trackId)
            }
        }
    }
    val shape = if (circle) CircleShape else RoundedCornerShape(cornerRadius)
    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(BeatsColors.Graphite),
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
                tint = BeatsColors.AshDim,
                modifier = Modifier.size(size * 0.42f),
            )
        }
    }
}

@Composable
fun QualityBadge(badge: String, isHiRes: Boolean) {
    val bg = if (isHiRes) BeatsColors.HiResGoldBg else Color(0x14FFFFFF)
    val fg = if (isHiRes) BeatsColors.HiResGold else BeatsColors.Ash
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(4.dp))
            .background(bg)
            .padding(horizontal = 6.dp, vertical = 2.5.dp),
    ) {
        Text(
            text = badge.uppercase(Locale.US),
            color = fg,
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
            maxLines = 1,
        )
    }
}

/**
 * Animated 3-bar Signal Green audio equalizer indicator shown on every currently playing track.
 * Only runs the infinite frame animation while actively playing (zero idle frames when paused).
 */
@Composable
fun PlayingBarsIndicator(isPlaying: Boolean, modifier: Modifier = Modifier) {
    val heights = if (isPlaying) {
        val inf = rememberInfiniteTransition(label = "bars")
        val b1 by inf.animateFloat(
            initialValue = 0.30f,
            targetValue = 1.0f,
            animationSpec = infiniteRepeatable(tween(450, easing = LinearEasing), RepeatMode.Reverse),
            label = "b1",
        )
        val b2 by inf.animateFloat(
            initialValue = 0.95f,
            targetValue = 0.25f,
            animationSpec = infiniteRepeatable(tween(360, easing = LinearEasing), RepeatMode.Reverse),
            label = "b2",
        )
        val b3 by inf.animateFloat(
            initialValue = 0.40f,
            targetValue = 0.95f,
            animationSpec = infiniteRepeatable(tween(520, easing = LinearEasing), RepeatMode.Reverse),
            label = "b3",
        )
        listOf(b1, b2, b3)
    } else {
        listOf(0.32f, 0.32f, 0.32f)
    }
    Row(
        modifier = modifier.height(16.dp).width(18.dp),
        horizontalArrangement = Arrangement.spacedBy(2.5.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.Bottom,
    ) {
        heights.forEach { frac ->
            Box(
                modifier = Modifier
                    .width(3.5.dp)
                    .height(16.dp * frac)
                    .clip(RoundedCornerShape(2.dp))
                    .background(BeatsColors.SignalGreen),
            )
        }
    }
}

/**
 * High-readability audiophile track row (long-press opens track actions):
 * [01 / 3-bar] [46dp art] [title / artist · album] [codec badge] [duration]
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TrackRow(
    track: FfiTrack,
    index: Int? = null,
    isCurrent: Boolean,
    isPlaying: Boolean,
    showMenu: Boolean = true,
    onClick: () -> Unit,
    onMoreClick: () -> Unit = {},
) {
    val rowBg = if (isCurrent) BeatsColors.PlayingRowBg else Color.Transparent
    val haptic = LocalHapticFeedback.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(rowBg)
            .combinedClickable(
                onClick = onClick,
                onLongClick = if (showMenu) {
                    {
                        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                        onMoreClick()
                    }
                } else {
                    null
                },
            )
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier.width(24.dp),
            contentAlignment = Alignment.Center,
        ) {
            if (isCurrent) {
                PlayingBarsIndicator(isPlaying = isPlaying)
            } else if (index != null) {
                Text(
                    text = String.format(Locale.US, "%02d", index + 1),
                    color = BeatsColors.AshDim,
                    fontSize = 13.sp,
                    textAlign = TextAlign.Center,
                )
            }
        }
        Spacer(Modifier.width(8.dp))
        TrackArtwork(trackId = track.id, size = 46.dp, cornerRadius = 7.dp)
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.title.ifBlank { "Untitled" },
                color = if (isCurrent) BeatsColors.SignalGreen else BeatsColors.Chalk,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val sub = buildString {
                append(track.artist.ifBlank { "Unknown Artist" })
                if (track.album.isNotBlank()) {
                    append(" · ")
                    append(track.album)
                }
            }
            Text(
                text = sub,
                color = BeatsColors.Ash,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(top = 1.dp),
            )
        }
        val badgeLabel = track.qualityBadge?.takeIf { it.isNotBlank() } ?: track.codec.takeIf { it.isNotBlank() }
        if (badgeLabel != null) {
            Spacer(Modifier.width(6.dp))
            QualityBadge(badge = badgeLabel, isHiRes = track.isHires)
        }
        Spacer(Modifier.width(7.dp))
        Text(
            text = formatDuration(track.durationSec),
            color = BeatsColors.Ash,
            fontSize = 12.5.sp,
            textAlign = TextAlign.End,
            modifier = Modifier.width(38.dp),
        )
    }
}
