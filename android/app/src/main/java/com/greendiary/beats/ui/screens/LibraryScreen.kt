package com.greendiary.beats.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiSongSort
import uniffi.beats_android_ffi.FfiTrack

sealed class DetailTarget {
    data class Album(val album: String, val artist: String, val sampleId: Long) : DetailTarget()
    data class Artist(val name: String, val sampleId: Long) : DetailTarget()
    data class Genre(val name: String) : DetailTarget()
    data class Playlist(val id: Long, val name: String, val sampleId: Long?) : DetailTarget()
    data class Smart(val title: String, val tracks: List<FfiTrack>) : DetailTarget()
}

private enum class LibraryTab(val label: String) {
    Songs("Songs"),
    Albums("Albums"),
    Artists("Artists"),
    Playlists("Playlists"),
    Genres("Genres"),
    Folders("Folders"),
}

@Composable
fun LibraryScreen(
    detailTarget: DetailTarget?,
    onOpenDetail: (DetailTarget) -> Unit,
    onCloseDetail: () -> Unit,
    onPickFolder: () -> Unit,
    onImportM3u: () -> Unit,
    onExportM3u: (Long, String) -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val scan by BeatsCoreHolder.scanProgress.collectAsState()
    val stats by BeatsCoreHolder.libraryStats.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()

    if (detailTarget != null) {
        CollectionDetailView(
            target = detailTarget,
            libVer = libVer,
            currentTrackId = snapshot.currentTrack?.id,
            isPlaying = snapshot.isPlaying,
            onBack = onCloseDetail,
            onExportM3u = onExportM3u,
            onTrackMore = onTrackMore,
        )
        return
    }

    var activeTab by remember { mutableStateOf(LibraryTab.Songs) }
    var songSort by remember { mutableStateOf(FfiSongSort.ARTIST) }
    var showCreatePlaylist by remember { mutableStateOf(false) }
    var newPlaylistName by remember { mutableStateOf("") }

    Column(modifier = Modifier.fillMaxSize().background(BeatsColors.Canvas)) {
        // Header
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column {
                Text("Library", color = Color.White, fontSize = 26.sp, fontWeight = FontWeight.Bold)
                val countText = stats?.let { "${it.totalTracks} tracks · ${it.totalAlbums} albums · ${it.losslessCount} lossless" } ?: "Local Audio"
                Text(countText, color = BeatsColors.TextSecondary, fontSize = 12.sp)
            }
            Row {
                IconButton(onClick = onPickFolder) {
                    Icon(Icons.Rounded.CreateNewFolder, contentDescription = "Add Folder", tint = Color.White)
                }
                IconButton(onClick = { BeatsCoreHolder.core.startRescan() }) {
                    Icon(Icons.Rounded.Refresh, contentDescription = "Rescan", tint = BeatsColors.Green)
                }
            }
        }

        if (scan.running) {
            LinearProgressIndicator(
                progress = { if (scan.total > 0) (scan.scanned.toFloat() / scan.total.toFloat()).coerceIn(0f, 1f) else 0f },
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp).height(3.dp),
                color = BeatsColors.Green,
                trackColor = BeatsColors.Hairline,
            )
            Text(
                text = "Scanning library: ${scan.scanned} / ${scan.total}",
                color = BeatsColors.Green,
                fontSize = 11.sp,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            )
        }

        // Sub-tab pills
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LibraryTab.entries.forEach { tab ->
                FilterChip(
                    selected = activeTab == tab,
                    onClick = { activeTab = tab },
                    label = { Text(tab.label, fontSize = 13.sp) },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = BeatsColors.Green,
                        selectedLabelColor = Color.Black,
                    ),
                )
            }
        }

        when (activeTab) {
            LibraryTab.Songs -> {
                val tracks = remember(libVer, songSort) {
                    BeatsCoreHolder.core.listTracks(songSort, null)
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 16.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    listOf(
                        "Artist" to FfiSongSort.ARTIST,
                        "Title" to FfiSongSort.TITLE,
                        "Album" to FfiSongSort.ALBUM,
                        "Added" to FfiSongSort.ADDED,
                        "Plays" to FfiSongSort.PLAYS,
                        "Year" to FfiSongSort.YEAR,
                    ).forEach { (lbl, sort) ->
                        FilterChip(
                            selected = songSort == sort,
                            onClick = { songSort = sort },
                            label = { Text(lbl, fontSize = 11.sp) },
                        )
                    }
                }
                if (tracks.isEmpty()) {
                    EmptyLibraryCard(onPickFolder = onPickFolder)
                } else {
                    LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
                        itemsIndexed(tracks, key = { _, t -> t.id }) { idx, track ->
                            TrackRow(
                                track = track,
                                isCurrent = snapshot.currentTrack?.id == track.id,
                                isPlaying = snapshot.isPlaying,
                                onClick = { BeatsCoreHolder.playTrackList(tracks.map { it.id }, idx, false) },
                                onMoreClick = { onTrackMore(track) },
                            )
                        }
                    }
                }
            }

            LibraryTab.Albums -> {
                val albums = remember(libVer) { BeatsCoreHolder.core.listAlbums() }
                if (albums.isEmpty()) {
                    EmptyLibraryCard(onPickFolder = onPickFolder)
                } else {
                    LazyVerticalGrid(
                        columns = GridCells.Fixed(2),
                        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 110.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        items(albums) { alb ->
                            Column(
                                modifier = Modifier
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(BeatsColors.Card)
                                    .clickable {
                                        onOpenDetail(DetailTarget.Album(alb.album, alb.albumArtist, alb.sampleTrackId))
                                    }
                                    .padding(10.dp),
                            ) {
                                TrackArtwork(
                                    trackId = alb.sampleTrackId,
                                    size = 150.dp,
                                    cornerRadius = 8.dp,
                                    modifier = Modifier.fillMaxWidth().aspectRatio(1f),
                                )
                                Spacer(Modifier.height(8.dp))
                                Text(alb.album.ifBlank { "Unknown Album" }, color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text("${alb.albumArtist} · ${alb.trackCount} tracks", color = BeatsColors.TextSecondary, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }

            LibraryTab.Artists -> {
                val artists = remember(libVer) { BeatsCoreHolder.core.listArtists() }
                LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
                    items(artists) { art ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onOpenDetail(DetailTarget.Artist(art.name, art.sampleTrackId)) }
                                .padding(horizontal = 16.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TrackArtwork(trackId = art.sampleTrackId, size = 46.dp, cornerRadius = 23.dp)
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(art.name.ifBlank { "Unknown Artist" }, color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                                Text("${art.albumCount} albums · ${art.trackCount} tracks", color = BeatsColors.TextSecondary, fontSize = 12.sp)
                            }
                            Icon(Icons.Rounded.Person, contentDescription = null, tint = BeatsColors.TextTertiary, modifier = Modifier.size(18.dp))
                        }
                    }
                }
            }

            LibraryTab.Playlists -> {
                val playlists = remember(libVer) { BeatsCoreHolder.core.listPlaylists() }
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Button(
                        onClick = { showCreatePlaylist = true },
                        colors = ButtonDefaults.buttonColors(containerColor = BeatsColors.Green, contentColor = Color.Black),
                    ) {
                        Icon(Icons.Rounded.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("New Playlist", fontWeight = FontWeight.SemiBold)
                    }
                    OutlinedButton(onClick = onImportM3u) {
                        Icon(Icons.Rounded.FileUpload, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Import M3U")
                    }
                }
                LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
                    items(playlists, key = { it.id }) { pl ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onOpenDetail(DetailTarget.Playlist(pl.id, pl.name, pl.sampleTrackId)) }
                                .padding(horizontal = 16.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TrackArtwork(trackId = pl.sampleTrackId, size = 48.dp, cornerRadius = 8.dp)
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(pl.name, color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                                Text("${pl.trackCount} tracks", color = BeatsColors.TextSecondary, fontSize = 12.sp)
                            }
                            Icon(Icons.AutoMirrored.Rounded.PlaylistPlay, contentDescription = null, tint = BeatsColors.Green)
                        }
                    }
                }
            }

            LibraryTab.Genres -> {
                val genres = remember(libVer) { BeatsCoreHolder.core.listGenres() }
                LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
                    items(genres) { g ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onOpenDetail(DetailTarget.Genre(g.name)) }
                                .padding(horizontal = 16.dp, vertical = 13.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(Icons.Rounded.MusicNote, contentDescription = null, tint = BeatsColors.Green)
                            Spacer(Modifier.width(12.dp))
                            Text(g.name.ifBlank { "Unknown Genre" }, color = Color.White, fontSize = 15.sp, modifier = Modifier.weight(1f))
                            Text("${g.trackCount}", color = BeatsColors.TextSecondary, fontSize = 13.sp)
                        }
                    }
                }
            }

            LibraryTab.Folders -> {
                val folders = remember(libVer) { BeatsCoreHolder.core.listFolders() }
                Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Button(
                        onClick = onPickFolder,
                        colors = ButtonDefaults.buttonColors(containerColor = BeatsColors.Green, contentColor = Color.Black),
                    ) {
                        Icon(Icons.Rounded.CreateNewFolder, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Add Music Folder", fontWeight = FontWeight.SemiBold)
                    }
                }
                LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
                    items(folders) { f ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 11.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(Icons.Rounded.Folder, contentDescription = null, tint = BeatsColors.Green)
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(f.path, color = Color.White, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text("${f.trackCount} tracks", color = BeatsColors.TextSecondary, fontSize = 11.sp)
                            }
                            IconButton(onClick = {
                                BeatsCoreHolder.core.removeFolder(f.path)
                                BeatsCoreHolder.refreshLibrary()
                            }) {
                                Icon(Icons.Rounded.Delete, contentDescription = "Remove Folder", tint = BeatsColors.RoseCancel)
                            }
                        }
                    }
                }
            }
        }
    }

    if (showCreatePlaylist) {
        AlertDialog(
            onDismissRequest = { showCreatePlaylist = false },
            containerColor = BeatsColors.Surface,
            title = { Text("Create Playlist", color = Color.White) },
            text = {
                OutlinedTextField(
                    value = newPlaylistName,
                    onValueChange = { newPlaylistName = it },
                    label = { Text("Playlist name") },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    val trimmed = newPlaylistName.trim()
                    if (trimmed.isNotEmpty()) {
                        runCatching { BeatsCoreHolder.core.createPlaylist(trimmed) }
                        BeatsCoreHolder.refreshLibrary()
                        newPlaylistName = ""
                        showCreatePlaylist = false
                    }
                }) { Text("Create", color = BeatsColors.Green) }
            },
            dismissButton = {
                TextButton(onClick = { showCreatePlaylist = false }) { Text("Cancel", color = BeatsColors.TextSecondary) }
            },
        )
    }
}

@Composable
private fun EmptyLibraryCard(onPickFolder: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(24.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(BeatsColors.Card)
            .padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(Icons.Rounded.Folder, contentDescription = null, tint = BeatsColors.Green, modifier = Modifier.size(44.dp))
        Spacer(Modifier.height(10.dp))
        Text("No local music scanned yet", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(4.dp))
        Text("Pick a music folder on your phone to scan FLAC, ALAC, MP3, Opus, WAV, and synced .lrc files.", color = BeatsColors.TextSecondary, fontSize = 13.sp)
        Spacer(Modifier.height(14.dp))
        Button(
            onClick = onPickFolder,
            colors = ButtonDefaults.buttonColors(containerColor = BeatsColors.Green, contentColor = Color.Black),
        ) {
            Text("Add Music Folder", fontWeight = FontWeight.Bold)
        }
    }
}

@Composable
private fun CollectionDetailView(
    target: DetailTarget,
    libVer: Long,
    currentTrackId: Long?,
    isPlaying: Boolean,
    onBack: () -> Unit,
    onExportM3u: (Long, String) -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val tracks = remember(target, libVer) {
        when (target) {
            is DetailTarget.Album -> BeatsCoreHolder.core.listAlbumTracks(target.album, target.artist)
            is DetailTarget.Artist -> BeatsCoreHolder.core.listArtistTracks(target.name)
            is DetailTarget.Genre -> BeatsCoreHolder.core.listGenreTracks(target.name)
            is DetailTarget.Playlist -> BeatsCoreHolder.core.getPlaylistTracks(target.id)
            is DetailTarget.Smart -> target.tracks
        }
    }
    var title by remember(target) {
        mutableStateOf(
            when (target) {
                is DetailTarget.Album -> target.album
                is DetailTarget.Artist -> target.name
                is DetailTarget.Genre -> target.name
                is DetailTarget.Playlist -> target.name
                is DetailTarget.Smart -> target.title
            }
        )
    }
    var editingName by remember { mutableStateOf(false) }
    var draftName by remember(title) { mutableStateOf(title) }

    val artId: Long? = when (target) {
        is DetailTarget.Album -> target.sampleId
        is DetailTarget.Artist -> target.sampleId
        is DetailTarget.Playlist -> target.sampleId ?: tracks.firstOrNull()?.id
        else -> tracks.firstOrNull()?.id
    }

    Column(modifier = Modifier.fillMaxSize().background(BeatsColors.Canvas)) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back", tint = Color.White)
            }
            if (target is DetailTarget.Playlist && editingName) {
                OutlinedTextField(
                    value = draftName,
                    onValueChange = { draftName = it },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = {
                    val trimmed = draftName.trim()
                    if (trimmed.isNotEmpty()) {
                        runCatching { BeatsCoreHolder.core.renamePlaylist(target.id, trimmed) }
                        title = trimmed
                        BeatsCoreHolder.refreshLibrary()
                    }
                    editingName = false
                }) {
                    Icon(Icons.Rounded.Check, contentDescription = "Save name", tint = BeatsColors.SageConfirm)
                }
                IconButton(onClick = {
                    draftName = title
                    editingName = false
                }) {
                    Icon(Icons.Rounded.Close, contentDescription = "Cancel", tint = BeatsColors.RoseCancel)
                }
            } else {
                Text(
                    text = title.ifBlank { "Collection" },
                    color = Color.White,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (target is DetailTarget.Playlist) {
                    IconButton(onClick = { editingName = true }) {
                        Icon(Icons.Rounded.Edit, contentDescription = "Rename", tint = BeatsColors.TextSecondary)
                    }
                    IconButton(onClick = { onExportM3u(target.id, title) }) {
                        Icon(Icons.Rounded.FileDownload, contentDescription = "Export M3U8", tint = BeatsColors.TextSecondary)
                    }
                    IconButton(onClick = {
                        BeatsCoreHolder.core.deletePlaylist(target.id)
                        BeatsCoreHolder.refreshLibrary()
                        onBack()
                    }) {
                        Icon(Icons.Rounded.Delete, contentDescription = "Delete", tint = BeatsColors.RoseCancel)
                    }
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TrackArtwork(trackId = artId, size = 84.dp, cornerRadius = 12.dp)
            Spacer(Modifier.width(14.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text("${tracks.size} tracks", color = BeatsColors.TextSecondary, fontSize = 13.sp)
                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Button(
                        onClick = { BeatsCoreHolder.playTrackList(tracks.map { it.id }, 0, false) },
                        colors = ButtonDefaults.buttonColors(containerColor = BeatsColors.Green, contentColor = Color.Black),
                    ) {
                        Icon(Icons.Rounded.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Play", fontWeight = FontWeight.Bold)
                    }
                    OutlinedButton(onClick = { BeatsCoreHolder.playTrackList(tracks.map { it.id }, 0, true) }) {
                        Icon(Icons.Rounded.Shuffle, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Shuffle")
                    }
                }
            }
        }

        LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
            itemsIndexed(tracks, key = { idx, t -> "${t.id}_$idx" }) { idx, track ->
                TrackRow(
                    track = track,
                    isCurrent = currentTrackId == track.id,
                    isPlaying = isPlaying,
                    onClick = { BeatsCoreHolder.playTrackList(tracks.map { it.id }, idx, false) },
                    onMoreClick = { onTrackMore(track) },
                )
            }
        }
    }
}
