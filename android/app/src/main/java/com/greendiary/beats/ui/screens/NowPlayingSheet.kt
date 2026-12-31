package com.greendiary.beats.ui.screens

import androidx.compose.ui.res.stringResource
import com.greendiary.beats.R
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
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
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.BeatsSlimSlider
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.formatDuration
import com.greendiary.beats.ui.components.trackSpecSummary
import com.greendiary.beats.ui.theme.BeatsColors
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.FfiLyrics
import uniffi.beats_android_ffi.FfiRepeatMode
import uniffi.beats_android_ffi.FfiSleepMode
import kotlin.math.abs

/**
 * Legacy Windows Beats "Zz" Sleep Timer icon.
 */
@Composable
private fun LegacySleepZzIcon(
    tint: Color,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier.size(26.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = "Z",
            color = tint,
            fontSize = 15.sp,
            fontWeight = FontWeight.ExtraBold,
            modifier = Modifier.offset(x = (-4).dp, y = 2.dp),
        )
        Text(
            text = "z",
            color = tint,
            fontSize = 11.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.offset(x = 5.dp, y = (-4).dp),
        )
    }
}

/**
 * Legacy Windows Beats vector Shuffle icon (exact 24x24 geometry ported from src/ui/style.rs).
 */
@Composable
private fun LegacyShuffleIcon(
    active: Boolean,
    tint: Color,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier.size(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Canvas(modifier = Modifier.size(22.dp)) {
            val sc = size.minDimension / 24f
            val stroke = Stroke(
                width = (2.0f * sc).coerceAtLeast(1.8.dp.toPx()),
                cap = StrokeCap.Round,
                join = StrokeJoin.Round,
            )
            // Continuous bottom-left to top-right crossing path
            val pathMain = Path().apply {
                moveTo(2f * sc, 18f * sc)
                lineTo(4f * sc, 18f * sc)
                lineTo(5.8f * sc, 17.5f * sc)
                lineTo(7.27f * sc, 16.3f * sc)
                lineTo(12.73f * sc, 7.7f * sc)
                lineTo(14.2f * sc, 6.5f * sc)
                lineTo(16f * sc, 6f * sc)
                lineTo(22f * sc, 6f * sc)
            }
            drawPath(pathMain, color = tint, style = stroke)

            // Broken top-left to bottom-right path (clean gap at crossing)
            val pathTopLeft = Path().apply {
                moveTo(2f * sc, 6f * sc)
                lineTo(4f * sc, 6f * sc)
                lineTo(5.9f * sc, 6.6f * sc)
                lineTo(7.57f * sc, 8.2f * sc)
            }
            drawPath(pathTopLeft, color = tint, style = stroke)

            val pathBottomRight = Path().apply {
                moveTo(12.3f * sc, 15.75f * sc)
                lineTo(12.66f * sc, 16.2f * sc)
                lineTo(14.3f * sc, 17.5f * sc)
                lineTo(16f * sc, 18f * sc)
                lineTo(22f * sc, 18f * sc)
            }
            drawPath(pathBottomRight, color = tint, style = stroke)

            // Top-right & bottom-right arrowheads
            val arrowTop = Path().apply {
                moveTo(18f * sc, 2f * sc)
                lineTo(22f * sc, 6f * sc)
                lineTo(18f * sc, 10f * sc)
            }
            drawPath(arrowTop, color = tint, style = stroke)

            val arrowBottom = Path().apply {
                moveTo(18f * sc, 14f * sc)
                lineTo(22f * sc, 18f * sc)
                lineTo(18f * sc, 22f * sc)
            }
            drawPath(arrowBottom, color = tint, style = stroke)
        }
        Spacer(Modifier.height(3.dp))
        Box(
            modifier = Modifier
                .size(4.dp)
                .clip(CircleShape)
                .background(if (active) BeatsColors.SignalGreen else Color.Transparent),
        )
    }
}

/**
 * Legacy Windows Beats vector Repeat / Repeat-1 icon (exact geometry ported from src/ui/style.rs).
 */
@Composable
private fun LegacyRepeatIcon(
    mode: FfiRepeatMode,
    tint: Color,
    modifier: Modifier = Modifier,
) {
    val active = mode != FfiRepeatMode.OFF
    Column(
        modifier = modifier.size(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            modifier = Modifier.size(22.dp),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val rectW = size.width * 0.84f
                val rectH = size.height * 0.56f
                val left = (size.width - rectW) / 2f
                val top = (size.height - rectH) / 2f
                val right = left + rectW
                val bottom = top + rectH
                val strokePx = 1.85.dp.toPx()
                val cr = 4.dp.toPx()

                drawRoundRect(
                    color = tint,
                    topLeft = Offset(left, top),
                    size = Size(rectW, rectH),
                    cornerRadius = CornerRadius(cr, cr),
                    style = Stroke(width = strokePx),
                )
                val a = 3.6.dp.toPx()
                // Top-right & bottom-left directional ticks matching src/ui/style.rs
                drawLine(
                    color = tint,
                    start = Offset(right - a, top - a),
                    end = Offset(right, top),
                    strokeWidth = strokePx,
                    cap = StrokeCap.Round,
                )
                drawLine(
                    color = tint,
                    start = Offset(left + a, bottom + a),
                    end = Offset(left, bottom),
                    strokeWidth = strokePx,
                    cap = StrokeCap.Round,
                )
            }
            if (mode == FfiRepeatMode.ONE) {
                Text(
                    text = "1",
                    color = tint,
                    fontSize = 9.5.sp,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace,
                    lineHeight = 10.sp,
                )
            }
        }
        Spacer(Modifier.height(3.dp))
        Box(
            modifier = Modifier
                .size(4.dp)
                .clip(CircleShape)
                .background(if (active) BeatsColors.SignalGreen else Color.Transparent),
        )
    }
}

@Composable
fun NowPlayingSheet(
    onDismiss: () -> Unit,
    onOpenQueue: () -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val queue by BeatsCoreHolder.queue.collectAsState()
    val queueIndex by BeatsCoreHolder.queueIndex.collectAsState()
    val posSec by BeatsCoreHolder.positionSec.collectAsState()
    val liveSleepRem by BeatsCoreHolder.sleepRemainingSec.collectAsState()
    val ambient by BeatsCoreHolder.ambientColor.collectAsState()
    val lyrics by BeatsCoreHolder.lyrics.collectAsState()
    val lyricsLoading by BeatsCoreHolder.lyricsLoading.collectAsState()
    val audioSettings by BeatsCoreHolder.audioSettings.collectAsState()

    val track = snapshot.currentTrack ?: return
    val duration = snapshot.durationSec.coerceAtLeast(1.0)
    var showLyrics by remember { mutableStateOf(false) }
    var showSleepDialog by remember { mutableStateOf(false) }

    var dragging by remember { mutableStateOf(false) }
    var dragPos by remember { mutableFloatStateOf(posSec.toFloat()) }
    val displayPos = if (dragging) dragPos.toDouble() else posSec

    val animatedAmbient by animateColorAsState(
        targetValue = ambient,
        animationSpec = tween(420),
        label = stringResource(R.string.ui_npambient),
    )

    val sleepActive = snapshot.sleepMode != FfiSleepMode.Off
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current
    val density = LocalDensity.current
    val swipeThresholdPx = with(density) { 84.dp.toPx() }
    val maxSwipeDragPx = with(density) { 148.dp.toPx() }
    val artOffsetX = remember(track.id) { Animatable(0f) }
    var swipeDirection by remember { mutableIntStateOf(1) }
    LaunchedEffect(track.id) {
        delay(320L)
        swipeDirection = 1
    }
    val resolvedIdx = queueIndex ?: queue.indexOfFirst { it.id == track.id }.takeIf { it >= 0 }
    val wrapRepeatAll = snapshot.repeat == FfiRepeatMode.ALL
    val nextTrackId = remember(queue, resolvedIdx, wrapRepeatAll) {
        if (resolvedIdx == null || queue.size <= 1) null
        else when {
            resolvedIdx + 1 < queue.size -> queue[resolvedIdx + 1].id
            wrapRepeatAll -> queue.first().id
            else -> null
        }
    }
    val prevTrackId = remember(queue, resolvedIdx, wrapRepeatAll) {
        if (resolvedIdx == null || queue.size <= 1) null
        else when {
            resolvedIdx - 1 >= 0 -> queue[resolvedIdx - 1].id
            wrapRepeatAll -> queue.last().id
            else -> null
        }
    }
    val latestNextTrackId by rememberUpdatedState(nextTrackId)
    val latestPrevTrackId by rememberUpdatedState(prevTrackId)

    // Solid opaque VoidBlack base under ambient wash + full-screen pointer barrier
    // so lower screens are never visible and touches/scrolls never pass through.
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(BeatsColors.VoidBlack)
            .background(
                Brush.verticalGradient(
                    colorStops = arrayOf(
                        0.0f to animatedAmbient.copy(alpha = 0.88f),
                        0.56f to Color(0xFF141414),
                        1.0f to Color(0xFF0A0A0A),
                    )
                )
            )
            .pointerInput(Unit) {
                awaitPointerEventScope {
                    while (true) {
                        // Intercept hit-testing for the lower sibling without consuming child events
                        awaitPointerEvent(PointerEventPass.Final)
                    }
                }
            }
            .statusBarsPadding()
            .navigationBarsPadding(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 18.dp, vertical = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            // Top bar: Chevron down | Playing from / Album | Balanced spacer
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconButton(onClick = onDismiss, modifier = Modifier.size(38.dp)) {
                    Icon(
                        imageVector = Icons.Rounded.KeyboardArrowDown,
                        contentDescription = stringResource(R.string.ui_collapse),
                        tint = BeatsColors.Chalk,
                        modifier = Modifier.size(28.dp),
                    )
                }
                Column(
                    modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = stringResource(R.string.ui_playing_from_library),
                        color = Color(0xB8FFFFFF),
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 1.sp,
                        maxLines = 1,
                    )
                    Text(
                        text = track.album.ifBlank { "Local Library" },
                        color = BeatsColors.Chalk,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Spacer(Modifier.size(38.dp))
            }

            Spacer(Modifier.height(8.dp))

            // Centered Artwork / Lyrics segmented pill (Sleep Timer & Queue relocated to bottom bar)
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(999.dp))
                    .background(Color(0x52000000))
                    .border(1.dp, Color(0x22FFFFFF), RoundedCornerShape(999.dp))
                    .padding(3.dp),
            ) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(if (!showLyrics) Color(0x2EFFFFFF) else Color.Transparent)
                        .clickable { showLyrics = false }
                        .padding(horizontal = 16.dp, vertical = 6.dp),
                ) {
                    Text(
                        text = stringResource(R.string.ui_artwork),
                        color = if (!showLyrics) BeatsColors.Chalk else BeatsColors.Ash,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(if (showLyrics) Color(0x2EFFFFFF) else Color.Transparent)
                        .clickable { showLyrics = true }
                        .padding(horizontal = 16.dp, vertical = 6.dp),
                ) {
                    Text(
                        text = stringResource(R.string.ui_lyrics),
                        color = if (showLyrics) BeatsColors.Chalk else BeatsColors.Ash,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }

            Spacer(Modifier.height(10.dp))

            // Central Stage: Enlarged Square Swipeable Artwork (Right = Prev, Left = Next) OR Karaoke Lyrics
            BoxWithConstraints(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                contentAlignment = Alignment.Center,
            ) {
                if (!showLyrics) {
                    val artSide = minOf(maxWidth, maxHeight)
                    val dragX = artOffsetX.value
                    val dragProgress = (abs(dragX) / swipeThresholdPx).coerceIn(0f, 1f)
                    val dragAlpha = (1f - (abs(dragX) / (maxSwipeDragPx * 2.2f))).coerceIn(0.60f, 1f)
                    val peekTrackId = when {
                        dragX < -4f -> nextTrackId
                        dragX > 4f -> prevTrackId
                        else -> null
                    }
                    if (peekTrackId != null) {
                        val peekDir = if (dragX < 0f) 1f else -1f
                        val peekShiftPx = with(density) { 42.dp.toPx() } * (1f - dragProgress) * peekDir
                        Box(
                            modifier = Modifier
                                .size(artSide)
                                .graphicsLayer {
                                    translationX = peekShiftPx
                                    val s = 0.90f + (0.05f * dragProgress)
                                    scaleX = s
                                    scaleY = s
                                    alpha = (dragProgress * 0.55f).coerceIn(0f, 0.55f)
                                },
                        ) {
                            TrackArtwork(
                                trackId = peekTrackId,
                                size = artSide,
                                cornerRadius = 18.dp,
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                    }
                    Box(
                        modifier = Modifier
                            .size(artSide)
                            .pointerInput(track.id) {
                                detectHorizontalDragGestures(
                                    onDragEnd = {
                                        val finalX = artOffsetX.value
                                        when {
                                            finalX >= swipeThresholdPx -> {
                                                swipeDirection = -1
                                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                                BeatsCoreHolder.prevTrack()
                                                scope.launch {
                                                    if (latestPrevTrackId != null) {
                                                        artOffsetX.animateTo(
                                                            targetValue = maxSwipeDragPx * 1.15f,
                                                            animationSpec = tween(110),
                                                        )
                                                    }
                                                    artOffsetX.animateTo(
                                                        targetValue = 0f,
                                                        animationSpec = spring(
                                                            dampingRatio = Spring.DampingRatioMediumBouncy,
                                                            stiffness = Spring.StiffnessMedium,
                                                        ),
                                                    )
                                                }
                                            }
                                            finalX <= -swipeThresholdPx -> {
                                                swipeDirection = 1
                                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                                BeatsCoreHolder.nextTrack()
                                                scope.launch {
                                                    if (latestNextTrackId != null) {
                                                        artOffsetX.animateTo(
                                                            targetValue = -maxSwipeDragPx * 1.15f,
                                                            animationSpec = tween(110),
                                                        )
                                                    }
                                                    artOffsetX.animateTo(
                                                        targetValue = 0f,
                                                        animationSpec = spring(
                                                            dampingRatio = Spring.DampingRatioMediumBouncy,
                                                            stiffness = Spring.StiffnessMedium,
                                                        ),
                                                    )
                                                }
                                            }
                                            else -> {
                                                scope.launch {
                                                    artOffsetX.animateTo(
                                                        targetValue = 0f,
                                                        animationSpec = spring(
                                                            dampingRatio = Spring.DampingRatioMediumBouncy,
                                                            stiffness = Spring.StiffnessMedium,
                                                        ),
                                                    )
                                                }
                                            }
                                        }
                                    },
                                    onDragCancel = {
                                        scope.launch {
                                            artOffsetX.animateTo(
                                                targetValue = 0f,
                                                animationSpec = spring(stiffness = Spring.StiffnessMedium),
                                            )
                                        }
                                    },
                                    onHorizontalDrag = { change, dragAmount ->
                                        change.consume()
                                        scope.launch {
                                            val nextX = (artOffsetX.value + dragAmount)
                                                .coerceIn(-maxSwipeDragPx, maxSwipeDragPx)
                                            artOffsetX.snapTo(nextX)
                                        }
                                    },
                                )
                            }
                            .graphicsLayer {
                                translationX = dragX
                                alpha = dragAlpha
                            },
                    ) {
                        AnimatedContent(
                            targetState = track.id,
                            transitionSpec = {
                                val dir = swipeDirection
                                (slideInHorizontally(
                                    animationSpec = tween(240),
                                    initialOffsetX = { width -> dir * (width / 3) },
                                ) + fadeIn(animationSpec = tween(220)) + scaleIn(
                                    initialScale = 0.94f,
                                    animationSpec = tween(240),
                                )).togetherWith(
                                    slideOutHorizontally(
                                        animationSpec = tween(190),
                                        targetOffsetX = { width -> -dir * (width / 3) },
                                    ) + fadeOut(animationSpec = tween(180)) + scaleOut(
                                        targetScale = 0.94f,
                                        animationSpec = tween(190),
                                    ),
                                ).using(SizeTransform(clip = false))
                            },
                            label = "now_playing_art_transition",
                        ) { targetTrackId ->
                            TrackArtwork(
                                trackId = targetTrackId,
                                size = artSide,
                                cornerRadius = 18.dp,
                                modifier = Modifier
                                    .fillMaxSize()
                                    .shadow(26.dp, RoundedCornerShape(18.dp)),
                            )
                        }
                    }
                } else {
                    LyricsStage(
                        lyrics = lyrics,
                        isLoading = lyricsLoading,
                        positionSec = displayPos,
                        offsetSec = (audioSettings?.lyricsOffsetSec ?: 0f).toDouble(),
                        fontSp = (audioSettings?.lyricsFontSp ?: 22f).coerceIn(14f, 34f),
                        alignCenter = audioSettings?.lyricsAlignCenter ?: true,
                        onSeekLine = { sec -> BeatsCoreHolder.seekSec(sec) },
                        onRetryFetch = { BeatsCoreHolder.fetchLyricsManual(track.id) },
                    )
                }
            }

            Spacer(Modifier.height(10.dp))

            // Track title, artist, favorite heart
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = track.title.ifBlank { "Untitled" },
                        color = BeatsColors.Chalk,
                        fontSize = 22.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = track.artist.ifBlank { "Unknown Artist" },
                        color = Color(0xCCFFFFFF),
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 2.dp),
                    )
                }
                IconButton(
                    onClick = {
                        BeatsCoreHolder.runCoreWrite("Favorite", afterWrite = { BeatsCoreHolder.refreshLibrary() }) { core ->
                            core.toggleFavorite(track.id)
                        }
                    },
                ) {
                    Icon(
                        imageVector = if (track.favorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = stringResource(R.string.ui_favorite),
                        tint = if (track.favorite) BeatsColors.SignalGreen else Color(0xB8FFFFFF),
                        modifier = Modifier.size(26.dp),
                    )
                }
            }

            // Quality Spec Pill + Active Sleep Countdown
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val badgeBg = if (track.isHires) BeatsColors.HiResGoldBg else Color(0x1CFFFFFF)
                val badgeFg = if (track.isHires) BeatsColors.HiResGold else BeatsColors.ChalkSoft
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(badgeBg)
                        .padding(horizontal = 9.dp, vertical = 4.dp),
                ) {
                    Text(
                        text = trackSpecSummary(track),
                        color = badgeFg,
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        letterSpacing = 0.3.sp,
                    )
                }
                if (sleepActive) {
                    Spacer(Modifier.width(8.dp))
                    val sleepText = when (snapshot.sleepMode) {
                        FfiSleepMode.EndOfTrack -> "Sleep: End of track"
                        is FfiSleepMode.Minutes -> {
                            val rem = liveSleepRem ?: snapshot.sleepRemainingSec?.toLong() ?: 0L
                            "Sleep: ${rem / 60}m ${rem % 60}s"
                        }
                        FfiSleepMode.Off -> ""
                    }
                    if (sleepText.isNotEmpty()) {
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(6.dp))
                                .background(Color(0x261ED760))
                                .padding(horizontal = 9.dp, vertical = 4.dp),
                        ) {
                            Text(
                                text = sleepText,
                                color = BeatsColors.SignalGreen,
                                fontSize = 11.5.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
            }

            // Seamless Seek Scrubber (optimistic update + Rust coalescing)
            BeatsSlimSlider(
                value = displayPos.toFloat().coerceIn(0f, duration.toFloat()),
                valueRange = 0f..duration.toFloat(),
                onValueChange = { v ->
                    dragging = true
                    dragPos = v
                },
                onValueChangeFinished = {
                    val target = dragPos.toDouble()
                    BeatsCoreHolder.seekSec(target)
                    dragging = false
                },
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            )
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp).padding(bottom = 4.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(formatDuration(displayPos), color = Color(0xA6FFFFFF), fontSize = 12.5.sp)
                Text(formatDuration(duration), color = Color(0xA6FFFFFF), fontSize = 12.5.sp)
            }

            // Main Transport Controls: Legacy Shuffle | Prev | 66dp White Play/Pause | Next | Legacy Repeat
            Row(
                modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconButton(onClick = {
                    val nextShuffle = !snapshot.shuffle
                    BeatsCoreHolder.runCoreWrite("Transport") { core -> core.setShuffle(nextShuffle) }
                }) {
                    LegacyShuffleIcon(
                        active = snapshot.shuffle,
                        tint = if (snapshot.shuffle) BeatsColors.SignalGreen else Color(0xB8FFFFFF),
                    )
                }
                IconButton(onClick = { swipeDirection = -1; BeatsCoreHolder.prevTrack() }) {
                    Icon(
                        imageVector = Icons.Rounded.SkipPrevious,
                        contentDescription = stringResource(R.string.ui_previous),
                        tint = BeatsColors.Chalk,
                        modifier = Modifier.size(36.dp),
                    )
                }
                Box(
                    modifier = Modifier
                        .size(66.dp)
                        .clip(CircleShape)
                        .background(BeatsColors.Chalk)
                        .clickable { BeatsCoreHolder.togglePlayPause() },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = if (snapshot.isPlaying) "Pause" else "Play",
                        tint = BeatsColors.VoidBlack,
                        modifier = Modifier.size(34.dp),
                    )
                }
                IconButton(onClick = { swipeDirection = 1; BeatsCoreHolder.nextTrack() }) {
                    Icon(
                        imageVector = Icons.Rounded.SkipNext,
                        contentDescription = stringResource(R.string.ui_next),
                        tint = BeatsColors.Chalk,
                        modifier = Modifier.size(36.dp),
                    )
                }
                IconButton(
                    onClick = {
                        val nextRepeat = when (snapshot.repeat) {
                            FfiRepeatMode.OFF -> FfiRepeatMode.ALL
                            FfiRepeatMode.ALL -> FfiRepeatMode.ONE
                            FfiRepeatMode.ONE -> FfiRepeatMode.OFF
                        }
                        BeatsCoreHolder.runCoreWrite("Transport") { core -> core.setRepeat(nextRepeat) }
                    },
                ) {
                    LegacyRepeatIcon(
                        mode = snapshot.repeat,
                        tint = if (snapshot.repeat != FfiRepeatMode.OFF) BeatsColors.SignalGreen else Color(0xB8FFFFFF),
                    )
                }
            }

            // Relocated bottom utility row: [Sleep Timer (Zz)] on left | [Queue] on right
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 4.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Box(
                    modifier = Modifier
                        .size(40.dp)
                        .clip(CircleShape)
                        .clickable { showSleepDialog = true },
                    contentAlignment = Alignment.Center,
                ) {
                    LegacySleepZzIcon(
                        tint = if (sleepActive) BeatsColors.SignalGreen else Color(0xB8FFFFFF),
                    )
                    if (sleepActive) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.TopEnd)
                                .padding(top = 5.dp, end = 5.dp)
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(BeatsColors.SignalGreen),
                        )
                    }
                }

                IconButton(onClick = onOpenQueue, modifier = Modifier.size(40.dp)) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.QueueMusic,
                        contentDescription = stringResource(R.string.ui_queue),
                        tint = Color(0xB8FFFFFF),
                        modifier = Modifier.size(23.dp),
                    )
                }
            }

            Spacer(Modifier.height(4.dp))
        }
    }

    if (showSleepDialog) {
        SleepTimerSheet(
            current = snapshot.sleepMode,
            onSelect = { mode ->
                BeatsCoreHolder.setSleepTimer(mode)
                showSleepDialog = false
            },
            onDismiss = { showSleepDialog = false },
        )
    }
}

@Composable
private fun LyricsStage(
    lyrics: FfiLyrics?,
    isLoading: Boolean,
    positionSec: Double,
    offsetSec: Double,
    fontSp: Float,
    alignCenter: Boolean,
    onSeekLine: (Double) -> Unit,
    onRetryFetch: () -> Unit,
) {
    if (lyrics == null || (lyrics.synced.isEmpty() && lyrics.plain.isBlank())) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (isLoading) {
                CircularProgressIndicator(
                    color = BeatsColors.SignalGreen,
                    strokeWidth = 2.5.dp,
                    modifier = Modifier.size(30.dp),
                )
                Spacer(Modifier.height(14.dp))
                Text(
                    text = stringResource(R.string.ui_fetching_lyrics),
                    color = BeatsColors.Chalk,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    text = stringResource(R.string.ui_querying_lrclib_unison),
                    color = BeatsColors.Ash,
                    fontSize = 13.5.sp,
                    textAlign = TextAlign.Center,
                )
            } else {
                Text(
                    text = stringResource(R.string.ui_no_lyrics_found_for_this_track),
                    color = BeatsColors.Chalk,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    text = stringResource(R.string.ui_tap_below_to_query_lrclib_unison_or_place),
                    color = BeatsColors.Ash,
                    fontSize = 13.5.sp,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(14.dp))
                BeatsPill(label = stringResource(R.string.ui_fetch_lyrics), selected = true, onClick = onRetryFetch)
            }
        }
        return
    }

    if (lyrics.synced.isNotEmpty()) {
        val adjPos = positionSec + offsetSec
        var activeIdx = 0
        for (i in lyrics.synced.indices) {
            if (lyrics.synced[i].timeSec <= adjPos) activeIdx = i else break
        }

        val listState = rememberLazyListState()
        LaunchedEffect(activeIdx) {
            listState.animateScrollToItem((activeIdx - 2).coerceAtLeast(0))
        }
        val align = if (alignCenter) TextAlign.Center else TextAlign.Start
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(vertical = 36.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            itemsIndexed(lyrics.synced, key = { idx, line -> "$idx-${line.timeSec}" }) { idx, line ->
                val isActive = idx == activeIdx
                val sz = if (isActive) fontSp.sp else (fontSp * 0.78f).coerceAtLeast(14f).sp
                Text(
                    text = line.text.ifBlank { "♪" },
                    color = if (isActive) BeatsColors.Chalk else Color(0x6BFFFFFF),
                    fontSize = sz,
                    fontWeight = if (isActive) FontWeight.Bold else FontWeight.SemiBold,
                    lineHeight = (sz.value * 1.32f).sp,
                    textAlign = align,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .heightIn(min = 48.dp)
                        .clickable { onSeekLine(line.timeSec) }
                        .padding(vertical = 6.dp),
                )
            }
        }
    } else {
        // Plain unsynced lyrics
        val lines = remember(lyrics.plain) { lyrics.plain.lines() }
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            itemsIndexed(lines, key = { idx, _ -> idx }) { _, line ->
                Text(
                    text = line,
                    color = BeatsColors.ChalkSoft,
                    fontSize = 17.sp,
                    lineHeight = 25.sp,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SleepTimerSheet(
    current: FfiSleepMode,
    onSelect: (FfiSleepMode) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = BeatsColors.SheetBg,
        contentColor = BeatsColors.Chalk,
        shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 26.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(stringResource(R.string.ui_sleep_timer), color = BeatsColors.Chalk, fontSize = 18.sp, fontWeight = FontWeight.Bold)
            Spacer(Modifier.height(4.dp))
            val options = listOf(
                "Off" to FfiSleepMode.Off,
                "End of current track" to FfiSleepMode.EndOfTrack,
                "15 minutes" to FfiSleepMode.Minutes(15u),
                "30 minutes" to FfiSleepMode.Minutes(30u),
                "45 minutes" to FfiSleepMode.Minutes(45u),
                "60 minutes" to FfiSleepMode.Minutes(60u),
            )
            options.forEach { (label, mode) ->
                val active = current == mode
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(if (active) Color(0x241ED760) else BeatsColors.RowDarkBg)
                        .clickable { onSelect(mode) }
                        .padding(horizontal = 14.dp, vertical = 14.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = label,
                        color = if (active) BeatsColors.SignalGreen else BeatsColors.Chalk,
                        fontSize = 15.sp,
                        fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                    )
                    if (active) {
                        Text(stringResource(R.string.ui_active), color = BeatsColors.SignalGreen, fontSize = 13.sp, fontWeight = FontWeight.Bold)
                    }
                }
            }
        }
    }
}
