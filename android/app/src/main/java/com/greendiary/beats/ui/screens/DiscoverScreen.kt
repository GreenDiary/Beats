package com.greendiary.beats.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.HighQuality
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.NewReleases
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.TrendingUp
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiSmartList
import uniffi.beats_android_ffi.FfiTrack

private data class SmartTile(
    val title: String,
    val subtitle: String,
    val kind: FfiSmartList,
    val icon: ImageVector,
    val accent: Color,
)

@Composable
fun DiscoverScreen(
    onOpenDetail: (DetailTarget) -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
    var query by remember { mutableStateOf("") }

    val smartTiles = remember {
        listOf(
            SmartTile("Recently Played", "Jump back in", FfiSmartList.RECENTLY_PLAYED, Icons.Rounded.History, BeatsColors.Green),
            SmartTile("Most Played", "Top rotation", FfiSmartList.MOST_PLAYED, Icons.Rounded.TrendingUp, Color(0xFF38BDF8)),
            SmartTile("Recently Added", "Fresh arrivals", FfiSmartList.RECENTLY_ADDED, Icons.Rounded.NewReleases, Color(0xFFA78BFA)),
            SmartTile("Favorites", "Hearted tracks", FfiSmartList.FAVORITES, Icons.Rounded.Favorite, Color(0xFFF43F5E)),
            SmartTile("Never Played", "Unheard gems", FfiSmartList.NEVER_PLAYED, Icons.Rounded.AutoAwesome, Color(0xFFFB923C)),
            SmartTile("Discovery Mix", "Random shuffle", FfiSmartList.RANDOM_DISCOVERY, Icons.Rounded.Shuffle, Color(0xFF2DD4BF)),
            SmartTile("Lossless", "FLAC · ALAC · WAV", FfiSmartList.LOSSLESS, Icons.Rounded.GraphicEq, BeatsColors.Green),
            SmartTile("Hi-Res Audio", "24-bit / >48 kHz", FfiSmartList.HI_RES, Icons.Rounded.HighQuality, BeatsColors.HiResGold),
        )
    }

    Column(modifier = Modifier.fillMaxSize().background(BeatsColors.Canvas)) {
        Text(
            text = "Discover & Search",
            color = Color.White,
            fontSize = 26.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
        )

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Search songs, albums, artists, playlists...") },
            leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
            trailingIcon = {
                if (query.isNotEmpty()) {
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Rounded.Close, contentDescription = "Clear")
                    }
                }
            },
            singleLine = true,
            shape = RoundedCornerShape(14.dp),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 4.dp),
        )

        Spacer(Modifier.height(8.dp))

        if (query.isBlank()) {
            Text(
                text = "Smart Lists",
                color = BeatsColors.TextSecondary,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
            )
            LazyVerticalGrid(
                columns = GridCells.Fixed(2),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 110.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(smartTiles) { tile ->
                    Column(
                        modifier = Modifier
                            .clip(RoundedCornerShape(14.dp))
                            .background(BeatsColors.Card)
                            .clickable {
                                val tracks = BeatsCoreHolder.core.listSmartList(tile.kind)
                                onOpenDetail(DetailTarget.Smart(tile.title, tracks))
                            }
                            .padding(14.dp),
                    ) {
                        Icon(tile.icon, contentDescription = null, tint = tile.accent, modifier = Modifier.size(24.dp))
                        Spacer(Modifier.height(10.dp))
                        Text(tile.title, color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                        Text(tile.subtitle, color = BeatsColors.TextSecondary, fontSize = 11.sp)
                    }
                }
            }
        } else {
            val results = remember(query, libVer) { BeatsCoreHolder.core.searchLibrary(query) }
            LazyColumn(contentPadding = PaddingValues(bottom = 110.dp)) {
                if (results.tracks.isNotEmpty()) {
                    item {
                        Text(
                            "Tracks (${results.tracks.size})",
                            color = BeatsColors.Green,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                        )
                    }
                    itemsIndexed(results.tracks, key = { _, t -> t.id }) { idx, track ->
                        TrackRow(
                            track = track,
                            isCurrent = snapshot.currentTrack?.id == track.id,
                            isPlaying = snapshot.isPlaying,
                            onClick = { BeatsCoreHolder.playTrackList(results.tracks.map { it.id }, idx, false) },
                            onMoreClick = { onTrackMore(track) },
                        )
                    }
                }
                if (results.albums.isNotEmpty()) {
                    item {
                        Text(
                            "Albums (${results.albums.size})",
                            color = BeatsColors.Green,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }
                    items(results.albums.size) { i ->
                        val alb = results.albums[i]
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onOpenDetail(DetailTarget.Album(alb.album, alb.albumArtist, alb.sampleTrackId)) }
                                .padding(horizontal = 16.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column {
                                Text(alb.album, color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                                Text(alb.albumArtist, color = BeatsColors.TextSecondary, fontSize = 12.sp)
                            }
                        }
                    }
                }
                if (results.artists.isNotEmpty()) {
                    item {
                        Text(
                            "Artists (${results.artists.size})",
                            color = BeatsColors.Green,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }
                    items(results.artists.size) { i ->
                        val art = results.artists[i]
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onOpenDetail(DetailTarget.Artist(art.name, art.sampleTrackId)) }
                                .padding(horizontal = 16.dp, vertical = 10.dp),
                        ) {
                            Text(art.name, color = Color.White, fontSize = 14.sp)
                        }
                    }
                }
                if (results.playlists.isNotEmpty()) {
                    item {
                        Text(
                            "Playlists (${results.playlists.size})",
                            color = BeatsColors.Green,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }
                    items(results.playlists.size) { i ->
                        val pl = results.playlists[i]
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onOpenDetail(DetailTarget.Playlist(pl.id, pl.name, pl.sampleTrackId)) }
                                .padding(horizontal = 16.dp, vertical = 10.dp),
                        ) {
                            Text("${pl.name} (${pl.trackCount})", color = Color.White, fontSize = 14.sp)
                        }
                    }
                }
            }
        }
    }
}
