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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiSmartList
import uniffi.beats_android_ffi.FfiSongSort
import uniffi.beats_android_ffi.FfiTrack
import java.util.Calendar

private val HomeChips = listOf("All", "Discovery", "Favorites", "Most Played", "Lossless", "Hi-Res")

private data class QuickTileItem(
    val title: String,
    val coverTrackId: Long?,
    val target: DetailTarget,
)

private data class CarouselItem(
    val title: String,
    val subtitle: String,
    val coverTrackId: Long?,
    val target: DetailTarget,
)

@Composable
fun HomeScreen(
    onOpenDetail: (DetailTarget) -> Unit,
    onSeeAllSongs: () -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
    var activeChip by remember { mutableStateOf("All") }

    val playlists = remember(libVer) { BeatsCoreHolder.core.listPlaylists() }
    val albums = remember(libVer) { BeatsCoreHolder.core.listAlbums() }
    val filteredTracks = remember(libVer, activeChip) {
        when (activeChip) {
            "Discovery" -> BeatsCoreHolder.core.listSmartList(FfiSmartList.RANDOM_DISCOVERY)
            "Favorites" -> BeatsCoreHolder.core.listSmartList(FfiSmartList.FAVORITES)
            "Most Played" -> BeatsCoreHolder.core.listSmartList(FfiSmartList.MOST_PLAYED)
            "Lossless" -> BeatsCoreHolder.core.listSmartList(FfiSmartList.LOSSLESS)
            "Hi-Res" -> BeatsCoreHolder.core.listSmartList(FfiSmartList.HI_RES)
            else -> {
                val recent = BeatsCoreHolder.core.listSmartList(FfiSmartList.RECENTLY_PLAYED)
                if (recent.isNotEmpty()) recent else BeatsCoreHolder.core.listTracks(FfiSongSort.ADDED, null)
            }
        }
    }

    val quickTiles = remember(libVer, playlists, albums) {
        val list = mutableListOf<QuickTileItem>()
        playlists.take(4).forEach { pl ->
            val firstTrackId = runCatching { BeatsCoreHolder.core.getPlaylistTracks(pl.id).firstOrNull()?.id }.getOrNull()
            list.add(QuickTileItem(pl.name, firstTrackId, DetailTarget.Playlist(pl.id, pl.name)))
        }
        if (list.size < 4) {
            val fallbacks = listOf(
                Triple("Recently Played", FfiSmartList.RECENTLY_PLAYED, "Ordered by latest session"),
                Triple("Favorites", FfiSmartList.FAVORITES, "Hearted tracks"),
                Triple("Discovery Mix", FfiSmartList.RANDOM_DISCOVERY, "Fresh shuffle mix"),
                Triple("Most Played", FfiSmartList.MOST_PLAYED, "Top rotation"),
            )
            for ((name, kind, _) in fallbacks) {
                if (list.size >= 4) break
                val firstId = runCatching { BeatsCoreHolder.core.listSmartList(kind).firstOrNull()?.id }.getOrNull()
                list.add(QuickTileItem(name, firstId, DetailTarget.Smart(kind, name)))
            }
        }
        list
    }

    val carouselItems = remember(libVer, playlists, albums) {
        if (playlists.isNotEmpty()) {
            playlists.take(8).map { pl ->
                val firstId = runCatching { BeatsCoreHolder.core.getPlaylistTracks(pl.id).firstOrNull()?.id }.getOrNull()
                CarouselItem(
                    title = pl.name,
                    subtitle = "Playlist · ${pl.trackCount} tracks",
                    coverTrackId = firstId,
                    target = DetailTarget.Playlist(pl.id, pl.name),
                )
            }
        } else {
            albums.take(10).map { a ->
                CarouselItem(
                    title = a.album.ifBlank { "Unknown Album" },
                    subtitle = a.albumArtist.ifBlank { "Unknown Artist" },
                    coverTrackId = a.sampleTrackId,
                    target = DetailTarget.Album(a.album, a.albumArtist),
                )
            }
        }
    }

    val greeting = remember {
        when (Calendar.getInstance().get(Calendar.HOUR_OF_DAY)) {
            in 5..11 -> "Good Morning"
            in 12..16 -> "Good Afternoon"
            in 17..20 -> "Good Evening"
            else -> "Good Night"
        }
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 16.dp),
    ) {
        // Filter pills row
        item {
            LazyRow(
                horizontalArrangement = Arrangement.spacedBy(7.dp),
                modifier = Modifier.padding(bottom = 14.dp),
            ) {
                items(HomeChips) { chip ->
                    BeatsPill(
                        label = chip,
                        selected = activeChip == chip,
                        onClick = { activeChip = chip },
                    )
                }
            }
        }

        // 2x2 Quick Access Grid
        item {
            Column(
                verticalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(bottom = 18.dp),
            ) {
                quickTiles.chunked(2).forEach { pair ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        pair.forEach { tile ->
                            Row(
                                modifier = Modifier
                                    .weight(1f)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(BeatsColors.TileBg)
                                    .clickable { onOpenDetail(tile.target) }
                                    .padding(end = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                TrackArtwork(
                                    trackId = tile.coverTrackId,
                                    size = 46.dp,
                                    cornerRadius = 0.dp,
                                )
                                Spacer(Modifier.width(9.dp))
                                Text(
                                    text = tile.title,
                                    color = BeatsColors.Chalk,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    lineHeight = 15.sp,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        if (pair.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
            }
        }

        // Greeting + Horizontal Artwork Carousel
        item {
            Text(
                text = greeting,
                color = BeatsColors.Chalk,
                fontSize = 24.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.6).sp,
            )
            Text(
                text = "To get you started",
                color = BeatsColors.Ash,
                fontSize = 12.5.sp,
                modifier = Modifier.padding(top = 3.dp, bottom = 10.dp),
            )
            if (carouselItems.isNotEmpty()) {
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(11.dp),
                    modifier = Modifier.padding(bottom = 16.dp),
                ) {
                    items(carouselItems) { card ->
                        Column(
                            modifier = Modifier
                                .width(124.dp)
                                .clickable { onOpenDetail(card.target) },
                        ) {
                            TrackArtwork(
                                trackId = card.coverTrackId,
                                size = 124.dp,
                                cornerRadius = 10.dp,
                            )
                            Spacer(Modifier.height(7.dp))
                            Text(
                                text = card.title,
                                color = BeatsColors.Chalk,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = card.subtitle,
                                color = BeatsColors.Ash,
                                fontSize = 11.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(top = 2.dp),
                            )
                        }
                    }
                }
            }
        }

        // Recently played / filtered section header
        item {
            Row(
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = if (activeChip == "All") "Recently played" else activeChip,
                    color = BeatsColors.Chalk,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-0.2).sp,
                )
                Text(
                    text = "See all",
                    color = BeatsColors.Ash,
                    fontSize = 11.5.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.clickable(onClick = onSeeAllSongs),
                )
            }
        }

        if (filteredTracks.isEmpty()) {
            item {
                Text(
                    text = "No tracks match \"$activeChip\" yet. Add a music folder in Library → Folders.",
                    color = BeatsColors.Ash,
                    fontSize = 12.5.sp,
                    modifier = Modifier.padding(vertical = 16.dp),
                )
            }
        } else {
            val preview = filteredTracks.take(30)
            itemsIndexed(preview, key = { _, t -> t.id }) { idx, track ->
                TrackRow(
                    track = track,
                    index = idx,
                    isCurrent = snapshot.currentTrack?.id == track.id,
                    isPlaying = snapshot.isPlaying,
                    onClick = {
                        BeatsCoreHolder.playTrackList(
                            trackIds = filteredTracks.map { it.id },
                            startIndex = idx,
                            shuffle = false,
                        )
                    },
                    onMoreClick = { onTrackMore(track) },
                )
            }
        }

        item { Spacer(Modifier.height(14.dp)) }
    }
}
