package com.greendiary.beats.ui.screens

import androidx.compose.ui.res.stringResource
import com.greendiary.beats.R
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import kotlinx.coroutines.delay
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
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
import com.greendiary.beats.core.LibraryRepository
import com.greendiary.beats.ui.components.BeatsSearchBox
import com.greendiary.beats.ui.components.LocalBottomChromePadding
import com.greendiary.beats.ui.components.TrackArtwork
import com.greendiary.beats.ui.components.TrackRow
import com.greendiary.beats.ui.theme.BeatsColors
import uniffi.beats_android_ffi.FfiSongSort
import uniffi.beats_android_ffi.FfiTrack

@Composable
fun SearchScreen(
    isActive: Boolean = true,
    onOpenDetail: (DetailTarget) -> Unit,
    onTrackMore: (FfiTrack) -> Unit,
) {
    val snapshot by BeatsCoreHolder.playback.collectAsState()
    val libVer by BeatsCoreHolder.libraryVersion.collectAsState()
    var query by remember { mutableStateOf("") }
    val focusRequester = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current

    // Only request focus when Search is the settled active page (prevents off-screen
    // HorizontalPager beyondViewportPageCount pre-composition from stealing focus & skipping Library).
    LaunchedEffect(isActive) {
        if (isActive) {
            delay(120)
            runCatching {
                focusRequester.requestFocus()
                keyboardController?.show()
            }
        } else {
            focusManager.clearFocus(force = true)
            keyboardController?.hide()
        }
    }

    val trimmed = query.trim()
    val searchResults by produceState<uniffi.beats_android_ffi.FfiSearchResults?>(
        initialValue = null,
        trimmed,
        libVer,
    ) {
        if (trimmed.isEmpty()) {
            value = null
        } else {
            delay(200)
            value = LibraryRepository.searchLibrary(trimmed)
        }
    }
    val quickSuggestions by produceState(initialValue = emptyList<FfiTrack>(), libVer) {
        value = LibraryRepository.listTracks(FfiSongSort.PLAYS, null).take(12)
    }

    val bottomInset = maxOf(
        LocalBottomChromePadding.current,
        WindowInsets.ime.asPaddingValues().calculateBottomPadding(),
    )
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 14.dp + bottomInset),
    ) {
        item {
            Text(
                text = stringResource(R.string.ui_search),
                color = BeatsColors.Chalk,
                fontSize = 24.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.4).sp,
                modifier = Modifier.padding(bottom = 12.dp),
            )
            BeatsSearchBox(
                value = query,
                onValueChange = { query = it },
                placeholder = "What do you want to play?",
                modifier = Modifier.padding(bottom = 14.dp),
                focusRequester = focusRequester,
                canFocus = isActive,
            )
        }

        val results = searchResults
        if (trimmed.isNotEmpty() && results != null) {
            if (results.playlists.isNotEmpty()) {
                item {
                    Text(
                        text = "Playlists (${results.playlists.size})",
                        color = BeatsColors.Chalk,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.padding(top = 4.dp, bottom = 8.dp),
                    )
                }
                items(results.playlists, key = { "pl-${it.id}" }) { pl ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 8.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(BeatsColors.RowDarkBg)
                            .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                            .clickable { onOpenDetail(DetailTarget.Playlist(pl.id, pl.name)) }
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackArtwork(trackId = pl.sampleTrackId, size = 44.dp, cornerRadius = 8.dp)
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
                            )
                        }
                    }
                }
            }

            if (results.albums.isNotEmpty()) {
                item {
                    Text(
                        text = "Albums (${results.albums.size})",
                        color = BeatsColors.Chalk,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.padding(top = 8.dp, bottom = 8.dp),
                    )
                }
                items(results.albums.take(6), key = { "alb-${it.album}-${it.albumArtist}" }) { alb ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 8.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(BeatsColors.RowDarkBg)
                            .border(1.dp, Color(0x0FFFFFFF), RoundedCornerShape(12.dp))
                            .clickable { onOpenDetail(DetailTarget.Album(alb.album, alb.albumArtist)) }
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackArtwork(trackId = alb.sampleTrackId, size = 44.dp, cornerRadius = 8.dp)
                        Spacer(Modifier.width(12.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = alb.album.ifBlank { "Unknown Album" },
                                color = BeatsColors.Chalk,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${alb.albumArtist.ifBlank { "Unknown Artist" }} · ${alb.trackCount} tracks",
                                color = BeatsColors.Ash,
                                fontSize = 13.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }

            item {
                Text(
                    text = "Songs (${results.tracks.size})",
                    color = BeatsColors.Chalk,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(top = 6.dp, bottom = 8.dp),
                )
            }
            if (results.tracks.isEmpty()) {
                item {
                    Text(
                        text = "No local tracks match \"$trimmed\".",
                        color = BeatsColors.Ash,
                        fontSize = 14.sp,
                        modifier = Modifier.padding(vertical = 14.dp, horizontal = 4.dp),
                    )
                }
            } else {
                itemsIndexed(results.tracks, key = { _, t -> "sr-${t.id}" }) { idx, track ->
                    TrackRow(
                        track = track,
                        index = idx,
                        isCurrent = snapshot.currentTrack?.id == track.id,
                        isPlaying = snapshot.isPlaying,
                        onClick = {
                            BeatsCoreHolder.playTrackList(
                                trackIds = results.tracks.map { it.id },
                                startIndex = idx,
                                shuffle = false,
                            )
                        },
                        onMoreClick = { onTrackMore(track) },
                    )
                }
            }
        } else {
            item {
                Text(
                    text = stringResource(R.string.ui_quick_suggestions),
                    color = BeatsColors.Chalk,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(top = 6.dp, bottom = 8.dp),
                )
            }
            itemsIndexed(quickSuggestions, key = { _, t -> "qs-${t.id}" }) { idx, track ->
                TrackRow(
                    track = track,
                    index = idx,
                    isCurrent = snapshot.currentTrack?.id == track.id,
                    isPlaying = snapshot.isPlaying,
                    onClick = {
                        BeatsCoreHolder.playTrackList(
                            trackIds = quickSuggestions.map { it.id },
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
