package com.greendiary.beats.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.BeatsSearchBox
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiSmartList
import uniffi.beats_android_ffi.FfiSongSort
import uniffi.beats_android_ffi.FfiTrack

sealed class DetailTarget {
    data class Album(val album: String, val albumArtist: String) : DetailTarget()
    data class Artist(val artist: String) : DetailTarget()
    data class Genre(val genre: String) : DetailTarget()
    data class Playlist(val playlistId: Long, val name: String) : DetailTarget()
    data class Smart(val kind: FfiSmartList, val title: String) : DetailTarget()
}

enum class LibrarySubTab(val label: String) {
    Songs("Songs"),
    Playlists("Playlists"),
    Albums("Albums"),
    Artists("Artists"),
    Genres("Genres"),
    Folders("Folders"),
    SmartLists("Smart Lists"),
}

private data class SmartListMeta(
    val kind: FfiSmartList,
    val title: String,
    val desc: String,
)

private val AllSmartLists = listOf(
    SmartListMeta(FfiSmartList.RECENTLY_PLAYED, "Recently Played", "Ordered by latest session"),
    SmartListMeta(FfiSmartList.MOST_PLAYED, "Most Played", "Top rotation tracks"),
    SmartListMeta(FfiSmartList.RECENTLY_ADDED, "Recently Added", "Newest files from watched folders"),
    SmartListMeta(FfiSmartList.FAVORITES, "Favorites", "Hearted tracks across library"),
    SmartListMeta(FfiSmartList.NEVER_PLAYED, "Never Played", "Unheard albums and tracks"),
    SmartListMeta(FfiSmartList.RANDOM_DISCOVERY, "Random Discovery", "Fresh daily shuffle mix"),
    SmartListMeta(FfiSmartList.LOSSLESS, "Lossless", "FLAC / WAV / ALAC 16-bit+"),
    SmartListMeta(FfiSmartList.HI_RES, "Hi-Res Audio", "24-bit or 48 kHz+ master files"),
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun LibraryScreen(
    detailTarget: DetailTarget?,
    initialSubTab: LibrarySubTab = LibrarySubTab.Songs,
    onOpenDetail: (DetailTarget) -> Unit,
    onCloseDetail: () -> Unit,
    onPickFolder: () -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    if (detailTarget != null) {
        DetailScreen(
            target = detailTarget,
            onBack = onCloseDetail,
            onTrackMore = onTrackMore,
        )
        return
    }

    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val scan by BeatsCoreHolder.scanProgress.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()

    var subTab by remember(initialSubTab) { mutableStateOf(initialSubTab) }
    var songSort by remember { mutableStateOf(FfiSongSort.ADDED) }
    var songFilter by remember { mutableStateOf("") }
    var creatingPlaylist by remember { mutableStateOf(false) }
    var newPlaylistDraft by remember { mutableStateOf("") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp, vertical = 14.dp),
    ) {
        if (scan.running) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = "Scanning library (${scan.scanned}/${scan.total})...",
                    color = BeatsColors.SignalGreen,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            LinearProgressIndicator(
                progress = { if (scan.total > 0) scan.scanned.toFloat() / scan.total.toFloat() else 0f },
                color = BeatsColors.SignalGreen,
                trackColor = BeatsColors.Hairline,
                modifier = Modifier.fillMaxWidth().height(2.dp).padding(bottom = 8.dp),
            )
        }

        // 7 Library sub-tab pills
        LazyRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.padding(bottom = 14.dp),
        ) {
            items(LibrarySubTab.entries) { tab ->
                BeatsPill(
                    label = tab.label,
                    selected = subTab == tab,
                    onClick = { subTab = tab },
                )
            }
        }

        when (subTab) {
            LibrarySubTab.Songs -> {
                val tracks = remember(songSort, songFilter, libVer) {
                    BeatsCoreHolder.core.listTracks(songSort, songFilter.trim().ifEmpty { null })
                }
                Row(
                    modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column {
                        Text("Songs", color = BeatsColors.Chalk, fontSize = 24.sp, fontWeight = FontWeight.Bold)
                        Text("${tracks.size} tracks", color = BeatsColors.Ash, fontSize = 13.5.sp)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        BeatsPill(
                            label = "Shuffle",
                            small = true,
                            onClick = {
                                if (tracks.isNotEmpty()) {
                                    BeatsCoreHolder.playTrackList(tracks.map { it.id }, 0, shuffle = true)
                                }
                            },
                        )
                        BeatsPill(
                            label = "Play All",
                            selected = true,
                            small = true,
                            onClick = {
                                if (tracks.isNotEmpty()) {
                                    BeatsCoreHolder.playTrackList(tracks.map { it.id }, 0, shuffle = false)
                                }
                            },
                        )
                    }
                }

                BeatsSearchBox(
                    value = songFilter,
                    onValueChange = { songFilter = it },
                    placeholder = "Filter tracks...",
                    modifier = Modifier.padding(bottom = 10.dp),
                )

                val sorts = listOf(
                    FfiSongSort.ARTIST to "Artist",
                    FfiSongSort.TITLE to "Title",
                    FfiSongSort.ALBUM to "Album",
                    FfiSongSort.ADDED to "Added",
                    FfiSongSort.PLAYS to "Plays",
                    FfiSongSort.YEAR to "Year",
                )
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier.padding(bottom = 10.dp),
                ) {
                    items(sorts) { (s, label) ->
                        BeatsPill(
                            label = label,
                            selected = songSort == s,
                            small = true,
                            onClick = { songSort = s },
                        )
                    }
                }

                if (tracks.isEmpty()) {
                    EmptyLibraryHint(onPickFolder = onPickFolder)
                } else {
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                        contentPadding = PaddingValues(bottom = 14.dp),
                    ) {
                        itemsIndexed(tracks, key = { _, t -> t.id }) { idx, track ->
                            TrackRow(
                                track = track,
                                index = idx,
                                isCurrent = snapshot.currentTrack?.id == track.id,
                                isPlaying = snapshot.isPlaying,
                                onClick = {
                                    BeatsCoreHolder.playTrackList(tracks.map { it.id }, idx, shuffle = false)
                                },
                                onMoreClick = { onTrackMore(track) },
                            )
                        }
                    }
                }
            }

            LibrarySubTab.Playlists -> {
                val playlists = remember(libVer) { BeatsCoreHolder.core.listPlaylists() }
                Row(
                    modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column {
                        Text("Playlists", color = BeatsColors.Chalk, fontSize = 24.sp, fontWeight = FontWeight.Bold)
                        // "· M3U/M3U8" removed per Annotated Screenshot 5
                        Text("${playlists.size} saved", color = BeatsColors.Ash, fontSize = 13.5.sp)
                    }
                    // "Import M3U" button removed per Annotated Screenshot 5
                    BeatsPill(
                        label = "+ New",
                        selected = true,
                        small = true,
                        onClick = {
                            creatingPlaylist = true
                            newPlaylistDraft = ""
                        },
                    )
                }

                if (creatingPlaylist) {
                    InlineEditRow(
                        value = newPlaylistDraft,
                        onValueChange = { newPlaylistDraft = it },
                        placeholder = "New playlist name...",
                        onConfirm = {
                            val name = newPlaylistDraft.trim()
                            if (name.isNotEmpty()) {
                                runCatching { BeatsCoreHolder.core.createPlaylist(name) }
                                BeatsCoreHolder.refreshLibrary()
                            }
                            creatingPlaylist = false
                        },
                        onCancel = { creatingPlaylist = false },
                    )
                    Spacer(Modifier.height(8.dp))
                }

                LazyColumn(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    contentPadding = PaddingValues(bottom = 14.dp),
                ) {
                    items(playlists, key = { it.id }) { pl ->
                        val firstId = remember(pl.id, libVer) {
                            runCatching { BeatsCoreHolder.core.getPlaylistTracks(pl.id).firstOrNull()?.id }.getOrNull()
                        }
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .background(BeatsColors.RowDarkBg)
                                .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                                .clickable { onOpenDetail(DetailTarget.Playlist(pl.id, pl.name)) }
                                .padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TrackArtwork(trackId = firstId, size = 48.dp, cornerRadius = 8.dp)
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = pl.name,
                                    color = BeatsColors.Chalk,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = "${pl.trackCount} tracks",
                                    color = BeatsColors.Ash,
                                    fontSize = 13.sp,
                                    modifier = Modifier.padding(top = 2.dp),
                                )
                            }
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                                contentDescription = "Open",
                                tint = BeatsColors.Ash,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                    }
                }
            }

            LibrarySubTab.Albums -> {
                val albums = remember(libVer) { BeatsCoreHolder.core.listAlbums() }
                Text(
                    text = "Albums",
                    color = BeatsColors.Chalk,
                    fontSize = 24.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(bottom = 12.dp),
                )
                LazyVerticalGrid(
                    columns = GridCells.Fixed(2),
                    modifier = Modifier.weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                    contentPadding = PaddingValues(bottom = 14.dp),
                ) {
                    items(albums, key = { "${it.album}|${it.albumArtist}" }) { alb ->
                        Column(
                            modifier = Modifier.clickable {
                                onOpenDetail(DetailTarget.Album(alb.album, alb.albumArtist))
                            },
                        ) {
                            TrackArtwork(
                                trackId = alb.sampleTrackId,
                                size = 160.dp,
                                cornerRadius = 10.dp,
                                modifier = Modifier.fillMaxWidth().aspectRatio(1f),
                            )
                            Spacer(Modifier.height(7.dp))
                            Text(
                                text = alb.album.ifBlank { "Unknown Album" },
                                color = BeatsColors.Chalk,
                                fontSize = 14.5.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = buildString {
                                    append(alb.albumArtist.ifBlank { "Unknown Artist" })
                                    if (alb.year > 0) append(" · ${alb.year}")
                                },
                                color = BeatsColors.Ash,
                                fontSize = 12.5.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                    }
                }
            }

            LibrarySubTab.Artists -> {
                val artists = remember(libVer) { BeatsCoreHolder.core.listArtists() }
                Text(
                    text = "Artists",
                    color = BeatsColors.Chalk,
                    fontSize = 24.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(bottom = 12.dp),
                )
                LazyVerticalGrid(
                    columns = GridCells.Fixed(3),
                    modifier = Modifier.weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                    contentPadding = PaddingValues(bottom = 14.dp),
                ) {
                    items(artists, key = { it.name }) { art ->
                        Column(
                            modifier = Modifier.clickable { onOpenDetail(DetailTarget.Artist(art.name)) },
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(1f)
                                    .clip(CircleShape)
                                    .border(1.dp, BeatsColors.Hairline, CircleShape),
                            ) {
                                TrackArtwork(
                                    trackId = art.sampleTrackId,
                                    size = 110.dp,
                                    circle = true,
                                    modifier = Modifier.fillMaxSize(),
                                )
                            }
                            Spacer(Modifier.height(6.dp))
                            Text(
                                text = art.name.ifBlank { "Unknown Artist" },
                                color = BeatsColors.Chalk,
                                fontSize = 13.5.sp,
                                fontWeight = FontWeight.SemiBold,
                                textAlign = TextAlign.Center,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${art.trackCount} tracks",
                                color = BeatsColors.Ash,
                                fontSize = 12.sp,
                                textAlign = TextAlign.Center,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }

            LibrarySubTab.Genres -> {
                val genres = remember(libVer) { BeatsCoreHolder.core.listGenres() }
                LazyColumn(
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(bottom = 14.dp),
                ) {
                    item {
                        Text(
                            text = "Genres",
                            color = BeatsColors.Chalk,
                            fontSize = 24.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(bottom = 12.dp),
                        )
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            genres.forEach { g ->
                                Box(
                                    modifier = Modifier
                                        .clip(RoundedCornerShape(999.dp))
                                        .background(Color(0x17FFFFFF))
                                        .clickable { onOpenDetail(DetailTarget.Genre(g.name)) }
                                        .padding(horizontal = 14.dp, vertical = 8.dp),
                                ) {
                                    Text(
                                        text = "${g.name} (${g.trackCount})",
                                        color = BeatsColors.ChalkSoft,
                                        fontSize = 13.5.sp,
                                        fontWeight = FontWeight.Medium,
                                    )
                                }
                            }
                        }
                    }
                }
            }

            LibrarySubTab.Folders -> {
                val folders = remember(libVer) { BeatsCoreHolder.core.listFolders() }
                Row(
                    modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("Folders", color = BeatsColors.Chalk, fontSize = 24.sp, fontWeight = FontWeight.Bold)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        BeatsPill(
                            label = "Rescan",
                            small = true,
                            onClick = { BeatsCoreHolder.core.startRescan() },
                        )
                        BeatsPill(
                            label = "+ Add Folder",
                            selected = true,
                            small = true,
                            onClick = onPickFolder,
                        )
                    }
                }
                LazyColumn(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    contentPadding = PaddingValues(bottom = 14.dp),
                ) {
                    items(folders, key = { it.path }) { f ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .background(BeatsColors.RowDarkBg)
                                .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                                .padding(13.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                                Text(
                                    text = f.path,
                                    color = BeatsColors.Chalk,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                Text(
                                    text = "${f.trackCount} tracks",
                                    color = BeatsColors.Ash,
                                    fontSize = 12.5.sp,
                                    modifier = Modifier.padding(top = 2.dp),
                                )
                            }
                            BeatsPill(
                                label = "Remove",
                                small = true,
                                textColorOverride = BeatsColors.MutedRose,
                                onClick = {
                                    BeatsCoreHolder.unregisterSafFolder(f.path)
                                    runCatching { BeatsCoreHolder.core.removeFolder(f.path) }
                                    BeatsCoreHolder.refreshLibrary()
                                },
                            )
                        }
                    }
                }
            }

            LibrarySubTab.SmartLists -> {
                // Subtitle "8 auto-updated collections from your local SQLite index" removed per Annotated Screenshot 6
                Text(
                    text = "Smart Lists",
                    color = BeatsColors.Chalk,
                    fontSize = 24.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(bottom = 12.dp),
                )
                LazyColumn(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    contentPadding = PaddingValues(bottom = 14.dp),
                ) {
                    items(AllSmartLists, key = { it.kind.name }) { sl ->
                        val count = remember(libVer, sl.kind) {
                            BeatsCoreHolder.core.listSmartList(sl.kind).size
                        }
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .background(BeatsColors.RowDarkBg)
                                .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                                .clickable { onOpenDetail(DetailTarget.Smart(sl.kind, sl.title)) }
                                .padding(13.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                                Text(
                                    text = sl.title,
                                    color = BeatsColors.Chalk,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                Text(
                                    text = sl.desc,
                                    color = BeatsColors.Ash,
                                    fontSize = 13.sp,
                                    modifier = Modifier.padding(top = 2.dp),
                                )
                            }
                            BeatsPill(label = "$count", small = true, onClick = {
                                onOpenDetail(DetailTarget.Smart(sl.kind, sl.title))
                            })
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DetailScreen(
    target: DetailTarget,
    onBack: () -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()

    var playlistName by remember(target) {
        mutableStateOf(if (target is DetailTarget.Playlist) target.name else "")
    }
    var renaming by remember(target) { mutableStateOf(false) }
    var renameDraft by remember(target) { mutableStateOf(playlistName) }

    val tracks = remember(target, libVer) {
        when (target) {
            is DetailTarget.Album -> BeatsCoreHolder.core.listAlbumTracks(target.album, target.albumArtist)
            is DetailTarget.Artist -> BeatsCoreHolder.core.listArtistTracks(target.artist)
            is DetailTarget.Genre -> BeatsCoreHolder.core.listGenreTracks(target.genre)
            is DetailTarget.Playlist -> BeatsCoreHolder.core.getPlaylistTracks(target.playlistId)
            is DetailTarget.Smart -> BeatsCoreHolder.core.listSmartList(target.kind)
        }
    }

    val title = when (target) {
        is DetailTarget.Album -> target.album.ifBlank { "Unknown Album" }
        is DetailTarget.Artist -> target.artist.ifBlank { "Unknown Artist" }
        is DetailTarget.Genre -> target.genre
        is DetailTarget.Playlist -> playlistName.ifBlank { target.name }
        is DetailTarget.Smart -> target.title
    }
    val totalMins = (tracks.sumOf { it.durationSec } / 60.0).toInt()
    val subtitle = when (target) {
        is DetailTarget.Album -> "${target.albumArtist.ifBlank { "Unknown Artist" }} · ${tracks.size} tracks"
        is DetailTarget.Artist -> "Artist · ${tracks.size} tracks in library"
        is DetailTarget.Genre -> "Genre · ${tracks.size} tracks"
        is DetailTarget.Playlist -> "Saved Playlist · ${tracks.size} tracks · $totalMins min"
        is DetailTarget.Smart -> "Smart List · ${tracks.size} tracks · $totalMins min"
    }
    val isArtist = target is DetailTarget.Artist

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 14.dp),
    ) {
        // Detail Top Bar
        item {
            Row(
                modifier = Modifier.fillMaxWidth().padding(bottom = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(BeatsColors.TileBg)
                        .clickable(onClick = onBack)
                        .padding(start = 8.dp, end = 14.dp, top = 6.dp, bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowLeft,
                        contentDescription = "Back",
                        tint = BeatsColors.ChalkSoft,
                        modifier = Modifier.size(20.dp),
                    )
                    Text("Back", color = BeatsColors.ChalkSoft, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                }

                if (target is DetailTarget.Playlist) {
                    BeatsPill(
                        label = "Delete",
                        small = true,
                        textColorOverride = BeatsColors.MutedRose,
                        onClick = {
                            runCatching { BeatsCoreHolder.core.deletePlaylist(target.playlistId) }
                            BeatsCoreHolder.refreshLibrary()
                            onBack()
                        },
                    )
                }
            }
        }

        // Centered Hero Art + Title + Actions
        item {
            Column(
                modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                TrackArtwork(
                    trackId = tracks.firstOrNull()?.id,
                    size = 160.dp,
                    cornerRadius = 14.dp,
                    circle = isArtist,
                )
                Spacer(Modifier.height(12.dp))
                if (target is DetailTarget.Playlist && renaming) {
                    InlineEditRow(
                        value = renameDraft,
                        onValueChange = { renameDraft = it },
                        placeholder = "Playlist title...",
                        onConfirm = {
                            val newName = renameDraft.trim()
                            if (newName.isNotEmpty()) {
                                runCatching { BeatsCoreHolder.core.renamePlaylist(target.playlistId, newName) }
                                playlistName = newName
                                BeatsCoreHolder.refreshLibrary()
                            }
                            renaming = false
                        },
                        onCancel = { renaming = false },
                    )
                } else {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center,
                    ) {
                        Text(
                            text = title,
                            color = BeatsColors.Chalk,
                            fontSize = 23.sp,
                            fontWeight = FontWeight.Bold,
                            textAlign = TextAlign.Center,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (target is DetailTarget.Playlist) {
                            Spacer(Modifier.width(4.dp))
                            IconButton(
                                onClick = {
                                    renameDraft = title
                                    renaming = true
                                },
                                modifier = Modifier.size(30.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Edit,
                                    contentDescription = "Rename playlist",
                                    tint = BeatsColors.Ash,
                                    modifier = Modifier.size(17.dp),
                                )
                            }
                        }
                    }
                }
                Text(
                    text = subtitle,
                    color = BeatsColors.Ash,
                    fontSize = 13.5.sp,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(top = 3.dp),
                )
                Spacer(Modifier.height(12.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    BeatsPill(
                        label = "Play All",
                        selected = true,
                        onClick = {
                            if (tracks.isNotEmpty()) {
                                BeatsCoreHolder.playTrackList(tracks.map { it.id }, 0, shuffle = false)
                            }
                        },
                    )
                    BeatsPill(
                        label = "Shuffle",
                        onClick = {
                            if (tracks.isNotEmpty()) {
                                BeatsCoreHolder.playTrackList(tracks.map { it.id }, 0, shuffle = true)
                            }
                        },
                    )
                }
            }
        }

        if (tracks.isEmpty()) {
            item {
                Text(
                    text = "No tracks in this collection yet. Long-press any song to add tracks here.",
                    color = BeatsColors.Ash,
                    fontSize = 14.sp,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(vertical = 20.dp),
                )
            }
        } else {
            itemsIndexed(tracks, key = { _, t -> t.id }) { idx, track ->
                TrackRow(
                    track = track,
                    index = idx,
                    isCurrent = snapshot.currentTrack?.id == track.id,
                    isPlaying = snapshot.isPlaying,
                    onClick = {
                        BeatsCoreHolder.playTrackList(tracks.map { it.id }, idx, shuffle = false)
                    },
                    onMoreClick = { onTrackMore(track) },
                )
            }
        }

        item { Spacer(Modifier.height(14.dp)) }
    }
}

@Composable
private fun InlineEditRow(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    onConfirm: () -> Unit,
    onCancel: () -> Unit,
) {
    val canConfirm = value.isNotBlank()
    val focusRequester = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) {
        runCatching {
            focusRequester.requestFocus()
            keyboard?.show()
        }
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Color(0xFF1A1A1D))
            .border(1.dp, Color(0x2AFFFFFF), RoundedCornerShape(14.dp))
            .padding(start = 14.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(modifier = Modifier.weight(1f)) {
            if (value.isEmpty()) {
                Text(placeholder, color = BeatsColors.Ash, fontSize = 14.5.sp)
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                textStyle = TextStyle(color = BeatsColors.Chalk, fontSize = 14.5.sp, fontWeight = FontWeight.SemiBold),
                cursorBrush = SolidColor(BeatsColors.SignalGreen),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { if (canConfirm) onConfirm() }),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focusRequester),
            )
        }
        Box(
            modifier = Modifier
                .size(30.dp)
                .clip(CircleShape)
                .background(Color(0x16FFFFFF))
                .clickable(onClick = onCancel),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = Icons.Rounded.Close,
                contentDescription = "Cancel",
                tint = BeatsColors.Ash,
                modifier = Modifier.size(16.dp),
            )
        }
        Box(
            modifier = Modifier
                .size(30.dp)
                .clip(CircleShape)
                .background(if (canConfirm) BeatsColors.Chalk else Color(0x18FFFFFF))
                .clickable(enabled = canConfirm, onClick = onConfirm),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = Icons.Rounded.Check,
                contentDescription = "Save",
                tint = if (canConfirm) BeatsColors.VoidBlack else BeatsColors.AshDim,
                modifier = Modifier.size(17.dp),
            )
        }
    }
}

@Composable
private fun EmptyLibraryHint(onPickFolder: () -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("No music folders scanned yet", color = BeatsColors.Chalk, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(6.dp))
        Text(
            text = "Pick a folder on your device to index FLAC, Opus, MP3, AAC, WAV, and ALAC files.",
            color = BeatsColors.Ash,
            fontSize = 13.5.sp,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(14.dp))
        BeatsPill(label = "+ Add Folder", selected = true, onClick = onPickFolder)
    }
}
