package com.greendiary.beats.ui.screens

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
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import com.greendiary.beats.R
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiTrack
import kotlin.math.abs

private data class QueueRowItem(
    val uid: Long,
    val track: FfiTrack,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(onDismiss: () -> Unit) {
    val queue by BeatsCoreHolder.queue.collectAsState()
    val currentIndex by BeatsCoreHolder.queueIndex.collectAsState()
    val snapshot by BeatsCoreHolder.playback.collectAsState()

    var nextUid by remember { mutableLongStateOf(1L) }
    var displayQueue by remember {
        mutableStateOf(queue.mapIndexed { i, t -> QueueRowItem(i.toLong() + 1L, t) })
    }
    var displayCurrentIdx by remember { mutableStateOf<Int?>(currentIndex) }
    var dragStartIdx by remember { mutableStateOf<Int?>(null) }
    var draggingIdx by remember { mutableStateOf<Int?>(null) }
    var draggingUid by remember { mutableStateOf<Long?>(null) }
    var dragOffsetY by remember { mutableFloatStateOf(0f) }
    var autoScrollSpeedPxPerSec by remember { mutableFloatStateOf(0f) }
    var hasDragged by remember { mutableStateOf(false) }
    var removeRevealedIdx by remember { mutableStateOf<Int?>(null) }
    var pendingReorderCommit by remember { mutableStateOf(false) }

    val resolvedCurrentIndex = currentIndex
        ?: displayQueue.indexOfFirst { it.track.id == snapshot.currentTrack?.id }.takeIf { it >= 0 }
    val listState = rememberLazyListState(
        initialFirstVisibleItemIndex = ((resolvedCurrentIndex ?: 0) - 2).coerceAtLeast(0),
    )
    var hasInitialScrolled by remember { mutableStateOf(false) }
    var lastFocusedIndex by remember { mutableStateOf<Int?>(null) }
    val haptic = LocalHapticFeedback.current

    fun trySwapDraggedItem() {
        val curIdx = draggingIdx ?: return
        val uid = draggingUid ?: return
        val visible = listState.layoutInfo.visibleItemsInfo
        // Match by stable UID and wait for layout to reflect the latest swap
        // (eliminates ping-pong jitter when pointer events arrive mid-frame).
        val curInfo = visible.firstOrNull { it.key == uid } ?: return
        if (curInfo.index != curIdx) return

        val draggedMid = curInfo.offset + dragOffsetY + (curInfo.size * 0.5f)
        val hysteresis = curInfo.size * 0.12f

        val target = if (dragOffsetY > 0f && curIdx + 1 < displayQueue.size) {
            visible.firstOrNull { info ->
                info.index == curIdx + 1 &&
                    draggedMid > info.offset + (info.size * 0.5f) + hysteresis
            }
        } else if (dragOffsetY < 0f && curIdx - 1 >= 0) {
            visible.firstOrNull { info ->
                info.index == curIdx - 1 &&
                    draggedMid < info.offset + (info.size * 0.5f) - hysteresis
            }
        } else {
            null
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
    }

    // Dismiss any revealed × remove button when the user scrolls the queue
    LaunchedEffect(listState.isScrollInProgress) {
        if (listState.isScrollInProgress && draggingUid == null) {
            removeRevealedIdx = null
        }
    }

    // Keep the currently playing song focused in the queue drawer on open and track advance
    // without fighting manual scrolling or drag-to-reorder gestures.
    LaunchedEffect(resolvedCurrentIndex, displayQueue.size) {
        val idx = resolvedCurrentIndex ?: return@LaunchedEffect
        if (idx !in displayQueue.indices) return@LaunchedEffect
        if (draggingUid != null || pendingReorderCommit) return@LaunchedEffect
        val targetIdx = (idx - 2).coerceAtLeast(0)
        if (!hasInitialScrolled) {
            hasInitialScrolled = true
            lastFocusedIndex = idx
            listState.scrollToItem(targetIdx)
        } else if (lastFocusedIndex != idx) {
            lastFocusedIndex = idx
            val visible = listState.layoutInfo.visibleItemsInfo
            val allVisible = visible.isNotEmpty() && visible.size >= displayQueue.size
            val isComfortablyVisible = allVisible || (visible.size >= 3 &&
                idx in (visible.first().index + 1)..(visible.last().index - 1))
            if (!isComfortablyVisible) {
                listState.animateScrollToItem(targetIdx)
            }
        }
    }

    // Clear pending commit flag once the core queue emits its updated order
    LaunchedEffect(queue) {
        pendingReorderCommit = false
    }

    // Sync local working list whenever core queue updates and no drag/commit is in flight
    LaunchedEffect(queue, currentIndex, draggingUid, pendingReorderCommit) {
        if (draggingUid == null && !pendingReorderCommit) {
            val oldIds = displayQueue.map { it.track.id }
            val newIds = queue.map { it.id }
            if (oldIds != newIds) {
                var seed = nextUid.coerceAtLeast(displayQueue.maxOfOrNull { it.uid }?.plus(1L) ?: 1L)
                displayQueue = queue.map { t ->
                    val uid = seed
                    seed += 1L
                    QueueRowItem(uid, t)
                }
                nextUid = seed
            } else {
                displayQueue = displayQueue.zip(queue) { old, fresh -> old.copy(track = fresh) }
            }
            displayCurrentIdx = currentIndex
            val revealed = removeRevealedIdx
            if (revealed != null && revealed >= queue.size) {
                removeRevealedIdx = null
            }
        }
    }

    // Frame-paced smooth auto-scroll when dragging near the top or bottom viewport edge
    LaunchedEffect(autoScrollSpeedPxPerSec, draggingUid) {
        val uid = draggingUid ?: return@LaunchedEffect
        if (autoScrollSpeedPxPerSec == 0f) return@LaunchedEffect
        var lastNanos = withFrameNanos { it }
        while (draggingUid == uid && autoScrollSpeedPxPerSec != 0f) {
            val nowNanos = withFrameNanos { it }
            val dtSec = ((nowNanos - lastNanos) / 1_000_000_000f).coerceIn(0f, 0.05f)
            lastNanos = nowNanos
            val delta = autoScrollSpeedPxPerSec * dtSec
            if (abs(delta) > 0.25f) {
                val consumed = listState.scrollBy(delta)
                if (consumed == 0f) break
                // Keep dragged card glued under the user's finger and cascade swaps during edge scroll
                dragOffsetY = (dragOffsetY + consumed).coerceIn(-600f, 600f)
                trySwapDraggedItem()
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
                                        draggingUid = displayQueue[hit.index].uid
                                        dragOffsetY = 0f
                                        autoScrollSpeedPxPerSec = 0f
                                        hasDragged = false
                                        removeRevealedIdx = hit.index
                                    }
                                },
                                onDrag = { change, dragAmount ->
                                    val curIdx = draggingIdx ?: return@detectDragGesturesAfterLongPress
                                    val uid = draggingUid ?: return@detectDragGesturesAfterLongPress
                                    change.consume()
                                    dragOffsetY = (dragOffsetY + dragAmount.y).coerceIn(-600f, 600f)
                                    if (abs(dragOffsetY) > 10f) {
                                        hasDragged = true
                                        if (removeRevealedIdx != null) {
                                            removeRevealedIdx = null
                                        }
                                    }

                                    trySwapDraggedItem()

                                    // Compute continuous edge auto-scroll velocity
                                    val curInfo = listState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == uid }
                                    if (curInfo != null && curInfo.index == (draggingIdx ?: curIdx)) {
                                        val vpStart = listState.layoutInfo.viewportStartOffset
                                        val vpEnd = listState.layoutInfo.viewportEndOffset
                                        val edgeZone = 84f
                                        val draggedTop = curInfo.offset + dragOffsetY
                                        val draggedBottom = draggedTop + curInfo.size
                                        autoScrollSpeedPxPerSec = when {
                                            draggedBottom > vpEnd - edgeZone -> {
                                                val ratio = ((draggedBottom - (vpEnd - edgeZone)) / edgeZone).coerceIn(0.2f, 1.5f)
                                                620f * ratio
                                            }
                                            draggedTop < vpStart + edgeZone -> {
                                                val ratio = (((vpStart + edgeZone) - draggedTop) / edgeZone).coerceIn(0.2f, 1.5f)
                                                -620f * ratio
                                            }
                                            else -> 0f
                                        }
                                    }
                                },
                                onDragEnd = {
                                    val start = dragStartIdx
                                    val end = draggingIdx
                                    val moved = hasDragged
                                    dragStartIdx = null
                                    draggingIdx = null
                                    draggingUid = null
                                    dragOffsetY = 0f
                                    autoScrollSpeedPxPerSec = 0f
                                    hasDragged = false
                                    if (moved && start != null && end != null && start != end) {
                                        removeRevealedIdx = null
                                        pendingReorderCommit = true
                                        BeatsCoreHolder.runCoreWrite("Queue") { core -> core.reorderQueue(start.toUInt(), end.toUInt()) }
                                    } else if (start != null) {
                                        // Pure long-press without dragging: keep × remove button revealed
                                        removeRevealedIdx = start
                                    }
                                },
                                onDragCancel = {
                                    dragStartIdx = null
                                    draggingIdx = null
                                    draggingUid = null
                                    dragOffsetY = 0f
                                    autoScrollSpeedPxPerSec = 0f
                                    hasDragged = false
                                    if (!pendingReorderCommit) {
                                        var seed = nextUid
                                        displayQueue = BeatsCoreHolder.queue.value.map { t ->
                                            val uid = seed
                                            seed += 1L
                                            QueueRowItem(uid, t)
                                        }
                                        nextUid = seed
                                        displayCurrentIdx = BeatsCoreHolder.queueIndex.value
                                    }
                                },
                            )
                        },
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    itemsIndexed(displayQueue, key = { _, item -> item.uid }) { idx, item ->
                        val track = item.track
                        val isDragging = draggingUid == item.uid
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
                            Modifier.animateItem()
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
                                            BeatsCoreHolder.playTrackList(displayQueue.map { it.track.id }, idx, shuffle = false)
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
