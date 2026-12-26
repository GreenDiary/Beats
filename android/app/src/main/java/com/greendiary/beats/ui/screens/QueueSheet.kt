package com.greendiary.beats.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.AssistChip
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.theme.BeatsColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(onDismiss: () -> Unit) {
    val queue by BeatsCoreHolder.queue.collectAsState()
    val currentIdx by BeatsCoreHolder.queueIndex.collectAsState()

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = BeatsColors.Surface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(bottom = 24.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text("Up Next (${queue.size})", color = Color.White, fontSize = 18.sp, fontWeight = FontWeight.Bold)
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                AssistChip(
                    onClick = { BeatsCoreHolder.core.addSimilarToQueue() },
                    leadingIcon = { Icon(Icons.Rounded.AutoAwesome, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    label = { Text("+ Similar", fontSize = 12.sp) },
                )
                AssistChip(
                    onClick = { BeatsCoreHolder.core.shuffleQueue() },
                    leadingIcon = { Icon(Icons.Rounded.Shuffle, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    label = { Text("Shuffle", fontSize = 12.sp) },
                )
                AssistChip(
                    onClick = { BeatsCoreHolder.core.clearUpcomingQueue() },
                    leadingIcon = { Icon(Icons.Rounded.DeleteSweep, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    label = { Text("Clear", fontSize = 12.sp) },
                )
            }
            HorizontalDivider(color = BeatsColors.Hairline, modifier = Modifier.padding(vertical = 6.dp))

            LazyColumn(modifier = Modifier.heightIn(max = 420.dp)) {
                itemsIndexed(queue, key = { idx, t -> "${t.id}_$idx" }) { idx, track ->
                    val isCur = idx == currentIdx
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                BeatsCoreHolder.playTrackList(queue.map { it.id }, startIndex = idx, shuffle = false)
                            }
                            .padding(horizontal = 16.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackArtwork(trackId = track.id, size = 40.dp, cornerRadius = 6.dp)
                        Spacer(Modifier.width(10.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = track.title,
                                color = if (isCur) BeatsColors.Green else Color.White,
                                fontSize = 14.sp,
                                fontWeight = if (isCur) FontWeight.Bold else FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = track.artist,
                                color = BeatsColors.TextSecondary,
                                fontSize = 12.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (idx > 0) {
                            IconButton(
                                onClick = { BeatsCoreHolder.core.reorderQueue(idx.toUInt(), (idx - 1).toUInt()) },
                                modifier = Modifier.size(32.dp),
                            ) {
                                Icon(Icons.Rounded.KeyboardArrowUp, contentDescription = "Move Up", tint = BeatsColors.TextSecondary, modifier = Modifier.size(18.dp))
                            }
                        }
                        if (idx + 1 < queue.size) {
                            IconButton(
                                onClick = { BeatsCoreHolder.core.reorderQueue(idx.toUInt(), (idx + 1).toUInt()) },
                                modifier = Modifier.size(32.dp),
                            ) {
                                Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = "Move Down", tint = BeatsColors.TextSecondary, modifier = Modifier.size(18.dp))
                            }
                        }
                        IconButton(
                            onClick = { BeatsCoreHolder.core.removeFromQueue(idx.toUInt()) },
                            modifier = Modifier.size(32.dp),
                        ) {
                            Icon(Icons.Rounded.Close, contentDescription = "Remove", tint = BeatsColors.TextTertiary, modifier = Modifier.size(16.dp))
                        }
                    }
                }
            }
        }
    }
}
