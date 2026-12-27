package com.greendiary.beats.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DragHandle
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(onDismiss: () -> Unit) {
    val queue by BeatsCoreHolder.queue.collectAsState()
    val currentIndex by BeatsCoreHolder.queueIndex.collectAsState()
    val snapshot by BeatsCoreHolder.playback.collectAsState()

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
                modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Queue", color = BeatsColors.Chalk, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                    Text(" (${queue.size})", color = BeatsColors.Ash, fontSize = 14.sp)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    BeatsPill(
                        label = "+Similar",
                        small = true,
                        onClick = { BeatsCoreHolder.core.addSimilarToQueue() },
                    )
                    BeatsPill(
                        label = "Shuffle",
                        small = true,
                        onClick = { BeatsCoreHolder.core.shuffleQueue() },
                    )
                    BeatsPill(
                        label = "Clear",
                        small = true,
                        onClick = { BeatsCoreHolder.core.clearUpcomingQueue() },
                    )
                }
            }

            if (queue.isEmpty()) {
                Text(
                    text = "Queue is empty. Tap any track to start playing.",
                    color = BeatsColors.Ash,
                    fontSize = 13.sp,
                    modifier = Modifier.padding(vertical = 24.dp),
                )
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxWidth().height(420.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    itemsIndexed(queue, key = { idx, t -> "${t.id}-$idx" }) { idx, track ->
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            IconButton(
                                onClick = {
                                    if (idx > 0) {
                                        BeatsCoreHolder.core.reorderQueue(idx.toUInt(), (idx - 1).toUInt())
                                    }
                                },
                                modifier = Modifier.size(26.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.DragHandle,
                                    contentDescription = "Move up",
                                    tint = BeatsColors.AshDim,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                            androidx.compose.foundation.layout.Box(modifier = Modifier.weight(1f)) {
                                TrackRow(
                                    track = track,
                                    index = idx,
                                    isCurrent = currentIndex == idx,
                                    isPlaying = snapshot.isPlaying,
                                    showMenu = false,
                                    onClick = {
                                        BeatsCoreHolder.playTrackList(queue.map { it.id }, idx, shuffle = false)
                                    },
                                )
                            }
                            IconButton(
                                onClick = { BeatsCoreHolder.core.removeFromQueue(idx.toUInt()) },
                                modifier = Modifier.size(26.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Close,
                                    contentDescription = "Remove",
                                    tint = BeatsColors.AshDim,
                                    modifier = Modifier.size(15.dp),
                                )
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    }
}
