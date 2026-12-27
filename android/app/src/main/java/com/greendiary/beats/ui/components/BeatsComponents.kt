package com.greendiary.beats.ui.components

import android.graphics.Bitmap
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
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

fun trackSpecSummary(t: FfiTrack): String {
    val parts = mutableListOf<String>()
    if (t.codec.isNotBlank()) parts.add(t.codec.uppercase(Locale.US))
    if (t.sampleRateHz > 0u) {
        val khz = t.sampleRateHz.toDouble() / 1000.0
        val khzStr = if (khz % 1.0 == 0.0) "${khz.toInt()} kHz" else String.format(Locale.US, "%.1f kHz", khz)
        parts.add(khzStr)
    }
    if (t.bitDepth > 0u && t.lossless) {
        parts.add("${t.bitDepth}-bit")
    } else if (t.bitrateKbps > 0u) {
        parts.add("${t.bitrateKbps} kbps")
    }
    if (t.channels > 0u) {
        parts.add("${t.channels} ch")
    }
    return parts.joinToString(" · ").ifBlank { t.codec.ifBlank { "AUDIO" } }
}

/**
 * Floating Obsidian #121212 main surface with 6dp horizontal margin, 18dp corner radius,
 * subtle 1dp hairline border, and smooth radial cover-art ambient wash at the top.
 */
@Composable
fun AmbientObsidianSurface(
    ambientColor: Color,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val animatedAmbient by animateColorAsState(
        targetValue = ambientColor,
        animationSpec = tween(durationMillis = 420),
        label = "ambientSurface",
    )
    Box(
        modifier = modifier
            .fillMaxSize()
            .padding(horizontal = 6.dp)
            .clip(RoundedCornerShape(18.dp))
            .background(BeatsColors.Obsidian)
            .background(
                Brush.radialGradient(
                    colorStops = arrayOf(
                        0.0f to animatedAmbient.copy(alpha = 0.56f),
                        0.44f to animatedAmbient.copy(alpha = 0.16f),
                        0.72f to Color.Transparent,
                    ),
                    center = Offset(540f, 0f),
                    radius = 960f,
                )
            )
            .border(1.dp, BeatsColors.SurfaceBorder, RoundedCornerShape(18.dp)),
        content = content,
    )
}

/**
 * High-contrast pill button matching `.pill` / `.pill.active` / `.pill-sm` from the UI kit.
 * Active state is Chalk White (#FFFFFF) with Void Black (#000000) text.
 */
@Composable
fun BeatsPill(
    label: String,
    selected: Boolean = false,
    small: Boolean = false,
    textColorOverride: Color? = null,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val bg = if (selected) BeatsColors.Chalk else BeatsColors.PillInactive
    val fg = textColorOverride ?: if (selected) BeatsColors.VoidBlack else BeatsColors.ChalkSoft
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .clickable(onClick = onClick)
            .padding(
                horizontal = if (small) 10.dp else 13.dp,
                vertical = if (small) 5.dp else 6.dp,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = fg,
            fontSize = if (small) 11.5.sp else 12.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
        )
    }
}

/**
 * Sleek 40x22dp toggle pill matching `.toggle-pill` in the UI kit.
 */
@Composable
fun BeatsTogglePill(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val bg by animateColorAsState(
        targetValue = if (checked) BeatsColors.SignalGreen else BeatsColors.ToggleOff,
        animationSpec = tween(150),
        label = "toggleBg",
    )
    val thumbOffset by animateDpAsState(
        targetValue = if (checked) 21.dp else 3.dp,
        animationSpec = tween(150),
        label = "toggleThumb",
    )
    Box(
        modifier = modifier
            .width(40.dp)
            .height(22.dp)
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .clickable { onCheckedChange(!checked) },
    ) {
        Box(
            modifier = Modifier
                .offset(x = thumbOffset, y = 3.dp)
                .size(16.dp)
                .clip(CircleShape)
                .background(BeatsColors.Chalk),
        )
    }
}

/**
 * Sleek 4dp thin scrubber / slider matching `.np-range` (white active fill + 12dp white circle thumb).
 */
@Composable
fun BeatsSlimSlider(
    value: Float,
    valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
    onValueChange: (Float) -> Unit,
    onValueChangeFinished: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
    activeColor: Color = BeatsColors.Chalk,
    inactiveColor: Color = Color(0x38FFFFFF),
) {
    var widthPx by remember { mutableFloatStateOf(1f) }
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(0.0001f)
    val fraction = ((value - valueRange.start) / span).coerceIn(0f, 1f)

    Box(
        modifier = modifier
            .height(28.dp)
            .onSizeChanged { widthPx = it.width.toFloat().coerceAtLeast(1f) }
            .pointerInput(valueRange) {
                detectTapGestures { offset ->
                    val f = (offset.x / widthPx).coerceIn(0f, 1f)
                    onValueChange(valueRange.start + f * span)
                    onValueChangeFinished?.invoke()
                }
            }
            .pointerInput(valueRange) {
                detectHorizontalDragGestures(
                    onDragEnd = { onValueChangeFinished?.invoke() },
                    onDragCancel = { onValueChangeFinished?.invoke() },
                    onHorizontalDrag = { change, _ ->
                        change.consume()
                        val f = (change.position.x / widthPx).coerceIn(0f, 1f)
                        onValueChange(valueRange.start + f * span)
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(modifier = Modifier.fillMaxWidth().height(16.dp)) {
            val cy = size.height / 2f
            val trackH = 4.dp.toPx()
            val thumbR = 6.dp.toPx()
            val usableW = (size.width - thumbR * 2f).coerceAtLeast(1f)
            val thumbX = thumbR + fraction * usableW

            drawRoundRect(
                color = inactiveColor,
                topLeft = Offset(0f, cy - trackH / 2f),
                size = Size(size.width, trackH),
                cornerRadius = CornerRadius(trackH / 2f, trackH / 2f),
            )
            drawRoundRect(
                color = activeColor,
                topLeft = Offset(0f, cy - trackH / 2f),
                size = Size(thumbX, trackH),
                cornerRadius = CornerRadius(trackH / 2f, trackH / 2f),
            )
            drawCircle(
                color = BeatsColors.Chalk,
                radius = thumbR,
                center = Offset(thumbX, cy),
            )
        }
    }
}

/**
 * Pill-shaped dark translucent search box matching `.search-box`.
 */
@Composable
fun BeatsSearchBox(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(999.dp))
            .background(BeatsColors.SearchBoxBg)
            .border(1.dp, Color(0x17FFFFFF), RoundedCornerShape(999.dp))
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = Icons.Rounded.Search,
            contentDescription = null,
            tint = BeatsColors.Ash,
            modifier = Modifier.size(16.dp),
        )
        Spacer(Modifier.width(9.dp))
        Box(modifier = Modifier.weight(1f)) {
            if (value.isEmpty()) {
                Text(
                    text = placeholder,
                    color = BeatsColors.Ash,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                textStyle = TextStyle(
                    color = BeatsColors.Chalk,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Normal,
                ),
                cursorBrush = SolidColor(BeatsColors.SignalGreen),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (value.isNotEmpty()) {
            Icon(
                imageVector = Icons.Rounded.Close,
                contentDescription = "Clear",
                tint = BeatsColors.Ash,
                modifier = Modifier
                    .size(16.dp)
                    .clickable { onValueChange("") },
            )
        }
    }
}

@Composable
fun TrackArtwork(
    trackId: Long?,
    size: Dp,
    cornerRadius: Dp = 8.dp,
    circle: Boolean = false,
    modifier: Modifier = Modifier,
) {
    var bitmap by remember(trackId) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(trackId) {
        bitmap = if (trackId != null) BeatsCoreHolder.loadCoverBitmap(trackId) else null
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
    val bg = if (isHiRes) BeatsColors.HiResGoldBg else Color(0x0FFFFFFF)
    val fg = if (isHiRes) BeatsColors.HiResGold else BeatsColors.Ash
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(4.dp))
            .background(bg)
            .padding(horizontal = 5.dp, vertical = 2.dp),
    ) {
        Text(
            text = badge.uppercase(Locale.US),
            color = fg,
            fontSize = 9.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
            maxLines = 1,
        )
    }
}

@Composable
fun PlayingBarsIndicator(isPlaying: Boolean, modifier: Modifier = Modifier) {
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
    val heights = if (isPlaying) listOf(b1, b2, b3) else listOf(0.32f, 0.32f, 0.32f)
    Row(
        modifier = modifier.height(13.dp).width(16.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.Bottom,
    ) {
        heights.forEach { frac ->
            Box(
                modifier = Modifier
                    .width(3.dp)
                    .height(13.dp * frac)
                    .clip(RoundedCornerShape(2.dp))
                    .background(BeatsColors.SignalGreen),
            )
        }
    }
}

/**
 * High-density audiophile track row matching `.track-row-wrap`:
 * [01 / 3-bar] [40dp art] [title / artist · album] [codec badge] [duration] [⋮]
 */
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
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(rowBg)
            .clickable(onClick = onClick)
            .padding(start = 8.dp, end = if (showMenu) 2.dp else 8.dp, top = 7.dp, bottom = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier.width(22.dp),
            contentAlignment = Alignment.Center,
        ) {
            if (isCurrent) {
                PlayingBarsIndicator(isPlaying = isPlaying)
            } else if (index != null) {
                Text(
                    text = String.format(Locale.US, "%02d", index + 1),
                    color = BeatsColors.AshDim,
                    fontSize = 11.5.sp,
                    textAlign = TextAlign.Center,
                )
            }
        }
        Spacer(Modifier.width(8.dp))
        TrackArtwork(trackId = track.id, size = 40.dp, cornerRadius = 6.dp)
        Spacer(Modifier.width(9.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.title.ifBlank { "Untitled" },
                color = if (isCurrent) BeatsColors.SignalGreen else BeatsColors.Chalk,
                fontSize = 13.sp,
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
                fontSize = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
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
            fontSize = 11.sp,
            textAlign = TextAlign.End,
            modifier = Modifier.width(32.dp),
        )
        if (showMenu) {
            Box(
                modifier = Modifier
                    .size(30.dp, 36.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(onClick = onMoreClick),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.MoreVert,
                    contentDescription = "Track options",
                    tint = BeatsColors.Ash,
                    modifier = Modifier.size(16.dp),
                )
            }
        }
    }
}

/**
 * Floating Mini-Player matching `.mini-player`:
 * 6dp horizontal margin, 14dp radius, 2dp white progress hairline along top edge,
 * ambient gradient wash, 40dp cover, title + artist · badge, heart + play/pause.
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
    val progress = if (snapshot.durationSec > 0.0) {
        (positionSec / snapshot.durationSec).toFloat().coerceIn(0f, 1f)
    } else 0f
    val animatedAmbient by animateColorAsState(
        targetValue = ambientColor,
        animationSpec = tween(360),
        label = "miniAmbient",
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 6.dp, end = 6.dp, top = 6.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(
                Brush.horizontalGradient(
                    colorStops = arrayOf(
                        0.0f to animatedAmbient.copy(alpha = 0.36f),
                        0.70f to Color(0xF5181818),
                        1.0f to Color(0xF5181818),
                    )
                )
            )
            .border(1.dp, Color(0x17FFFFFF), RoundedCornerShape(14.dp))
            .clickable(onClick = onOpenNowPlaying),
    ) {
        // 2dp top progress hairline
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(2.dp)
                .background(Color(0x24FFFFFF)),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth(progress)
                    .height(2.dp)
                    .background(BeatsColors.Chalk),
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TrackArtwork(trackId = track.id, size = 40.dp, cornerRadius = 7.dp)
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = track.title.ifBlank { "Untitled" },
                    color = BeatsColors.Chalk,
                    fontSize = 12.5.sp,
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
                    fontSize = 11.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            IconButton(
                onClick = { onToggleFavorite(track.id) },
                modifier = Modifier.size(34.dp),
            ) {
                Icon(
                    imageVector = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    contentDescription = "Favorite",
                    tint = if (track.favorite) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                    modifier = Modifier.size(19.dp),
                )
            }
            Spacer(Modifier.width(2.dp))
            IconButton(
                onClick = onTogglePlay,
                modifier = Modifier.size(34.dp),
            ) {
                Icon(
                    imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    contentDescription = if (snapshot.isPlaying) "Pause" else "Play",
                    tint = BeatsColors.Chalk,
                    modifier = Modifier.size(22.dp),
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
 * 4-destination bottom navigation matching `.bottom-nav`:
 * Pure Void Black #000000, active item white with an 18x2.5dp Signal Green top bar indicator.
 */
@Composable
fun BeatsBottomNav(
    activeTab: BeatsRootTab,
    onSelectTab: (BeatsRootTab) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(BeatsColors.VoidBlack)
            .navigationBarsPadding()
            .height(60.dp)
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BeatsRootTab.entries.forEach { tab ->
            val selected = tab == activeTab
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clickable { onSelectTab(tab) }
                    .padding(vertical = 4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Box(
                    modifier = Modifier
                        .width(18.dp)
                        .height(2.5.dp)
                        .clip(RoundedCornerShape(99.dp))
                        .background(if (selected) BeatsColors.SignalGreen else Color.Transparent),
                )
                Spacer(Modifier.height(5.dp))
                Icon(
                    imageVector = tab.icon,
                    contentDescription = tab.label,
                    tint = if (selected) BeatsColors.Chalk else BeatsColors.Ash,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    text = tab.label,
                    color = if (selected) BeatsColors.Chalk else BeatsColors.Ash,
                    fontSize = 10.5.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackActionSheet(
    track: FfiTrack,
    playlists: List<FfiPlaylist>,
    currentPlaylistId: Long? = null,
    onDismiss: () -> Unit,
    onPlayNext: () -> Unit,
    onEnqueue: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: (Long) -> Unit,
    onGoToAlbum: () -> Unit,
    onGoToArtist: () -> Unit,
    onRemoveFromPlaylist: (() -> Unit)? = null,
) {
    var pickingPlaylist by remember { mutableStateOf(false) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = BeatsColors.SheetBg,
        contentColor = BeatsColors.Chalk,
        shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .padding(bottom = 26.dp),
        ) {
            if (!pickingPlaylist) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TrackArtwork(trackId = track.id, size = 44.dp, cornerRadius = 8.dp)
                    Spacer(Modifier.width(10.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = track.title.ifBlank { "Untitled" },
                            color = BeatsColors.Chalk,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = "${track.artist.ifBlank { "Unknown Artist" }} · ${trackSpecSummary(track)}",
                            color = BeatsColors.Ash,
                            fontSize = 11.5.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                HorizontalDivider(color = BeatsColors.Hairline)
                Spacer(Modifier.height(6.dp))

                ActionSheetRow(Icons.Rounded.SkipNext, "Play Next") {
                    onPlayNext(); onDismiss()
                }
                ActionSheetRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to Queue") {
                    onEnqueue(); onDismiss()
                }
                ActionSheetRow(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to Playlist") {
                    pickingPlaylist = true
                }
                ActionSheetRow(
                    icon = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    label = if (track.favorite) "Remove from Favorites" else "Add to Favorites",
                    tint = if (track.favorite) BeatsColors.SignalGreen else BeatsColors.ChalkSoft,
                ) {
                    onToggleFavorite(); onDismiss()
                }
                if (track.album.isNotBlank()) {
                    ActionSheetRow(Icons.Rounded.Album, "Go to Album · ${track.album}") {
                        onGoToAlbum(); onDismiss()
                    }
                }
                if (track.artist.isNotBlank()) {
                    ActionSheetRow(Icons.Rounded.Person, "Go to Artist · ${track.artist}") {
                        onGoToArtist(); onDismiss()
                    }
                }
                if (currentPlaylistId != null && onRemoveFromPlaylist != null) {
                    ActionSheetRow(
                        icon = Icons.Rounded.DeleteOutline,
                        label = "Remove from Playlist",
                        tint = BeatsColors.MutedRose,
                    ) {
                        onRemoveFromPlaylist(); onDismiss()
                    }
                }
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = "Add \"${track.title}\" to...",
                        color = BeatsColors.Chalk,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(Modifier.width(8.dp))
                    BeatsPill(label = "Back", small = true, onClick = { pickingPlaylist = false })
                }
                if (playlists.isEmpty()) {
                    Text(
                        text = "No playlists yet. Create one in Library → Playlists.",
                        color = BeatsColors.Ash,
                        fontSize = 13.sp,
                        modifier = Modifier.padding(vertical = 16.dp),
                    )
                } else {
                    LazyColumn(
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.fillMaxWidth().height(260.dp),
                    ) {
                        items(playlists, key = { it.id }) { pl ->
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(BeatsColors.RowDarkBg)
                                    .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                                    .clickable {
                                        onAddToPlaylist(pl.id)
                                        onDismiss()
                                    }
                                    .padding(12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(pl.name, color = BeatsColors.Chalk, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                                    Text("${pl.trackCount} tracks", color = BeatsColors.Ash, fontSize = 11.sp)
                                }
                                BeatsPill(label = "+ Add", small = true, onClick = {
                                    onAddToPlaylist(pl.id)
                                    onDismiss()
                                })
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ActionSheetRow(
    icon: ImageVector,
    label: String,
    tint: Color = BeatsColors.ChalkSoft,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(19.dp))
        Spacer(Modifier.width(12.dp))
        Text(
            text = label,
            color = tint,
            fontSize = 13.sp,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
