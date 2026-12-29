package com.greendiary.beats.ui.components

import androidx.compose.ui.res.stringResource
import com.greendiary.beats.R
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiPlaylist
import uniffi.beats_android_ffi.FfiTrack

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
                    TrackArtwork(trackId = track.id, size = 48.dp, cornerRadius = 8.dp)
                    Spacer(Modifier.width(12.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = track.title.ifBlank { "Untitled" },
                            color = BeatsColors.Chalk,
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = "${track.artist.ifBlank { "Unknown Artist" }} · ${trackSpecSummary(track)}",
                            color = BeatsColors.Ash,
                            fontSize = 13.sp,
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
                        label = stringResource(R.string.ui_remove_from_playlist),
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
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(Modifier.width(8.dp))
                    BeatsPill(label = stringResource(R.string.ui_back), small = true, onClick = { pickingPlaylist = false })
                }
                if (playlists.isEmpty()) {
                    Text(
                        text = stringResource(R.string.ui_no_playlists_yet_create_one_in_library_pla),
                        color = BeatsColors.Ash,
                        fontSize = 14.sp,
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
                                    Text(pl.name, color = BeatsColors.Chalk, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                                    Text("${pl.trackCount} tracks", color = BeatsColors.Ash, fontSize = 13.sp)
                                }
                                BeatsPill(label = stringResource(R.string.ui_add), small = true, onClick = {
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
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(21.dp))
        Spacer(Modifier.width(12.dp))
        Text(
            text = label,
            color = tint,
            fontSize = 15.sp,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
