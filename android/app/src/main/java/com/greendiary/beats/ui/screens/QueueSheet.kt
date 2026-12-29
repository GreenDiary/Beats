package com.greendiary.beats.ui.screens

import androidx.compose.ui.res.stringResource
import com.greendiary.beats.R
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.FfiTrack
import kotlin.math.abs

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(onDismiss: () -> Unit) {
    val queue by BeatsCoreHolder.queue.collectAsState()
    val currentIndex by BeatsCoreHolder.queueIndex.collectAsState()
    val snapshot by BeatsCoreHolder.playback.collectAsState()

    var displayQueue by remember { mutableStateOf<List<FfiTrack>>(queue) }
    var displayCurrentIdx by remember { mutableStateOf<Int?>(currentIndex) }
    var dragStartIdx by remember { mutableStateOf<Int?>(null) }
    var draggingIdx by remember { mutableStateOf<Int?>(null) }
    var dragOffsetY by remember { mutableFloatStateOf(0f) }
    var hasDragged by remember { mutableStateOf(false) }
    var removeRevealedIdx by remember { mutableStateOf<Int?>(null) }

    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current

    // Dismiss any revealed × remove button when the user scrolls the queue
    LaunchedEffect(listState.isScrollInProgress) {
        if (listState.isScrollInProgress && draggingIdx == null) {
            removeRevealedIdx = null
        }
    }

    // Sync local working list whenever core queue updates and no drag is active
    LaunchedEffect(queue, currentIndex, draggingIdx) {
        if (draggingIdx == null) {
            displayQueue = queue
            displayCurrentIdx = currentIndex
            val revealed = removeRevealedIdx
            if (revealed != null && revealed >= queue.size) {
                removeRevealedIdx = null
            }
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = BeatsColors.SheetBg,
        contentColor = BeatsColors.Chalk,
        shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp)
                .padding(bottom = 24.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.ui_queue), color = BeatsColors.Chalk, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    Text(" (${displayQueue.size})", color = BeatsColors.Ash, fontSize = 15.sp)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    BeatsPill(
                        label = stringResource(R.string.ui_similar),
                        small = true,
                        onClick = {
                            removeRevealedIdx = null
                            BeatsCoreHolder.runCoreWrite("Queue") { core -> core.addSimilarToQueue() }
                        },
                    )
                    BeatsPill(
                        label = stringResource(R.string.ui_shuffle),
                        small = true,
                        onClick = {
                            removeRevealedIdx = null
                            BeatsCoreHolder.runCoreWrite("Queue") { core -> core.shuffleQueue() }
                        },
                    )
                    BeatsPill(
                        label = stringResource(R.string.ui_clear),
                        small = true,
                        onClick = {
                            removeRevealedIdx = null
                            BeatsCoreHolder.runCoreWrite("Queue") { core -> core.clearUpcomingQueue() }
                        },
                    )
                }
            }

            Text(
                text = stringResource(R.string.ui_hold_to_remove_hold_drag_to_reorder),
                color = BeatsColors.AshDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(bottom = 8.dp),
            )

            if (displayQueue.isEmpty()) {
                Text(
                    text = stringResource(R.string.ui_queue_is_empty_tap_any_track_to_start_play),
                    color = BeatsColors.Ash,
                    fontSize = 14.sp,
                    modifier = Modifier.padding(vertical = 24.dp),
                )
            } else {
                LazyColumn(
                    state = listState,
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(420.dp)
                        .pointerInput(Unit) {
                            detectDragGesturesAfterLongPress(
                                onDragStart = { offset ->
                                    val hit = listState.layoutInfo.visibleItemsInfo.firstOrNull { info ->
                                        offset.y.toInt() in info.offset..(info.offset + info.size)
                                    }
                                    if (hit != null && hit.index in displayQueue.indices) {
                                        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                        dragStartIdx = hit.index
                                        draggingIdx = hit.index
                                        dragOffsetY = 0f
                                        hasDragged = false
                                        removeRevealedIdx = hit.index
                                    }
                                },
                                onDrag = { change, dragAmount ->
                                    val curIdx = draggingIdx ?: return@detectDragGesturesAfterLongPress
                                    change.consume()
                                    dragOffsetY = (dragOffsetY + dragAmount.y).coerceIn(-600f, 600f)
                                    if (abs(dragOffsetY) > 10f) {
                                        hasDragged = true
                                        if (removeRevealedIdx != null) {
                                            removeRevealedIdx = null
                                        }
                                    }

                                    val visible = listState.layoutInfo.visibleItemsInfo
                                    val curInfo = visible.firstOrNull { it.index == curIdx }
                                    if (curInfo != null) {
                                        val draggedMid = curInfo.offset + dragOffsetY + (curInfo.size / 2f)
                                        val target = visible.firstOrNull { info ->
                                            info.index != curIdx &&
                                                draggedMid >= info.offset &&
                                                draggedMid <= info.offset + info.size
                                        }
                                        if (target != null && target.index in displayQueue.indices) {
                                            val from = curIdx
                                            val to = target.index
                                            val updated = displayQueue.toMutableList()
                                            val movedItem = updated.removeAt(from)
                                            updated.add(to, movedItem)
                                            displayQueue = updated

                                            // Keep active playing indicator aligned with the moved track
                                            displayCurrentIdx = when (val c = displayCurrentIdx) {
                                                null -> null
                                                from -> to
                                                in (from + 1)..to -> c - 1
                                                in to until from -> c + 1
                                                else -> c
                                            }

                                            dragOffsetY -= (target.offset - curInfo.offset)
                                            draggingIdx = to
                                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        }

                                        // Smooth auto-scroll when dragging near the top or bottom edge
                                        val vpStart = listState.layoutInfo.viewportStartOffset
                                        val vpEnd = listState.layoutInfo.viewportEndOffset
                                        val edgeZone = 72f
                                        val draggedTop = curInfo.offset + dragOffsetY
                                        val draggedBottom = draggedTop + curInfo.size
                                        val scrollDelta = when {
                                            draggedBottom > vpEnd - edgeZone -> 16f
                                            draggedTop < vpStart + edgeZone -> -16f
                                            else -> 0f
                                        }
                                        if (scrollDelta != 0f) {
                                            scope.launch { listState.scrollBy(scrollDelta) }
                                        }
                                    }
                                },
                                onDragEnd = {
                                    val start = dragStartIdx
                                    val end = draggingIdx
                                    val moved = hasDragged
                                    dragStartIdx = null
                                    draggingIdx = null
                                    dragOffsetY = 0f
                                    hasDragged = false
                                    if (moved && start != null && end != null && start != end) {
                                        removeRevealedIdx = null
                                        BeatsCoreHolder.runCoreWrite("Queue") { core -> core.reorderQueue(start.toUInt(), end.toUInt()) }
                                    } else if (start != null) {
                                        // Pure long-press without dragging: keep × remove button revealed
                                        removeRevealedIdx = start
                                    }
                                },
                                onDragCancel = {
                                    dragStartIdx = null
                                    draggingIdx = null
                                    dragOffsetY = 0f
                                    hasDragged = false
                                    displayQueue = BeatsCoreHolder.queue.value
                                    displayCurrentIdx = BeatsCoreHolder.queueIndex.value
                                },
                            )
                        },
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    itemsIndexed(displayQueue, key = { idx, t -> "${t.id}-$idx" }) { idx, track ->
                        val isDragging = draggingIdx == idx
                        val showRemove = removeRevealedIdx == idx && !hasDragged
                        val dragRowModifier = if (isDragging) {
                            Modifier
                                .zIndex(1f)
                                .graphicsLayer {
                                    translationY = dragOffsetY
                                    scaleX = 1.02f
                                    scaleY = 1.02f
                                }
                                .clip(RoundedCornerShape(10.dp))
                                .background(Color(0xFF222226))
                                .border(1.dp, BeatsColors.SignalGreen.copy(alpha = 0.55f), RoundedCornerShape(10.dp))
                        } else {
                            Modifier
                        }

                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .then(dragRowModifier),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(modifier = Modifier.weight(1f)) {
                                TrackRow(
                                    track = track,
                                    index = idx,
                                    isCurrent = displayCurrentIdx == idx,
                                    isPlaying = snapshot.isPlaying,
                                    showMenu = false,
                                    onClick = {
                                        if (removeRevealedIdx == idx) {
                                            removeRevealedIdx = null
                                        } else {
                                            removeRevealedIdx = null
                                            BeatsCoreHolder.playTrackList(displayQueue.map { it.id }, idx, shuffle = false)
                                        }
                                    },
                                )
                            }
                            AnimatedVisibility(
                                visible = showRemove,
                                enter = fadeIn() + scaleIn(initialScale = 0.8f),
                                exit = fadeOut() + scaleOut(targetScale = 0.8f),
                            ) {
                                IconButton(
                                    onClick = {
                                        removeRevealedIdx = null
                                        BeatsCoreHolder.runCoreWrite("Queue") { core -> core.removeFromQueue(idx.toUInt()) }
                                    },
                                    modifier = Modifier
                                        .padding(end = 4.dp)
                                        .size(32.dp)
                                        .clip(CircleShape)
                                        .background(Color(0x28FF5252)),
                                ) {
                                    Icon(
                                        imageVector = Icons.Rounded.Close,
                                        contentDescription = stringResource(R.string.ui_remove_from_queue),
                                        tint = BeatsColors.MutedRose,
                                        modifier = Modifier.size(17.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    }
}
