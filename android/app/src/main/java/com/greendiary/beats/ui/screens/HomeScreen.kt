package com.greendiary.beats.ui.screens

import androidx.compose.ui.res.stringResource
import com.greendiary.beats.R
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
import androidx.compose.runtime.produceState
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
import com.greendiary.beats.core.LibraryRepository
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.LocalBottomChromePadding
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

    val playlists by produceState(initialValue = emptyList(), libVer) {
        value = LibraryRepository.listPlaylists()
    }
    val albums by produceState(initialValue = emptyList(), libVer) {
        value = LibraryRepository.listAlbums()
    }
    val filteredTracks by produceState(initialValue = emptyList(), libVer, activeChip) {
        value = when (activeChip) {
            "Discovery" -> LibraryRepository.listSmartList(FfiSmartList.RANDOM_DISCOVERY)
            "Favorites" -> LibraryRepository.listSmartList(FfiSmartList.FAVORITES)
            "Most Played" -> LibraryRepository.listSmartList(FfiSmartList.MOST_PLAYED)
            "Lossless" -> LibraryRepository.listSmartList(FfiSmartList.LOSSLESS)
            "Hi-Res" -> LibraryRepository.listSmartList(FfiSmartList.HI_RES)
            else -> {
                val recent = LibraryRepository.listSmartList(FfiSmartList.RECENTLY_PLAYED)
                if (recent.isNotEmpty()) recent else LibraryRepository.listTracks(FfiSongSort.ADDED, null)
            }
        }
    }

    val quickTiles by produceState(initialValue = emptyList<QuickTileItem>(), libVer, playlists, albums) {
        val list = mutableListOf<QuickTileItem>()
        for (pl in playlists.take(4)) {
            list.add(QuickTileItem(pl.name, pl.sampleTrackId, DetailTarget.Playlist(pl.id, pl.name)))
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
                val firstId = LibraryRepository.getSmartListFirstTrackId(kind)
                list.add(QuickTileItem(name, firstId, DetailTarget.Smart(kind, name)))
            }
        }
        value = list
    }

    val carouselItems by produceState(initialValue = emptyList<CarouselItem>(), libVer, playlists, albums) {
        value = if (playlists.isNotEmpty()) {
            playlists.take(8).map { pl ->
                CarouselItem(
                    title = pl.name,
                    subtitle = "Playlist · ${pl.trackCount} tracks",
                    coverTrackId = pl.sampleTrackId,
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

    val bottomInset = LocalBottomChromePadding.current
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 14.dp + bottomInset),
    ) {
        // Filter pills row
        item {
            LazyRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(bottom = 14.dp),
            ) {
                items(HomeChips, key = { it }) { chip ->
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
                                    size = 50.dp,
                                    cornerRadius = 0.dp,
                                )
                                Spacer(Modifier.width(10.dp))
                                Text(
                                    text = tile.title,
                                    color = BeatsColors.Chalk,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    lineHeight = 17.sp,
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
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.6).sp,
                modifier = Modifier.padding(bottom = 12.dp),
            )
            if (carouselItems.isNotEmpty()) {
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    modifier = Modifier.padding(bottom = 18.dp),
                ) {
                    items(carouselItems, key = { "${it.title}-${it.subtitle}" }) { card ->
                        Column(
                            modifier = Modifier
                                .width(136.dp)
                                .clickable { onOpenDetail(card.target) },
                        ) {
                            TrackArtwork(
                                trackId = card.coverTrackId,
                                size = 136.dp,
                                cornerRadius = 10.dp,
                            )
                            Spacer(Modifier.height(7.dp))
                            Text(
                                text = card.title,
                                color = BeatsColors.Chalk,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = card.subtitle,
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
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-0.2).sp,
                )
                Text(
                    text = stringResource(R.string.ui_see_all),
                    color = BeatsColors.Ash,
                    fontSize = 13.5.sp,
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
                    fontSize = 14.sp,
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
