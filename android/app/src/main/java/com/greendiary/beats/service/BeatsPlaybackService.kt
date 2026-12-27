package com.greendiary.beats.service

import android.app.PendingIntent
import android.content.Intent
import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.greendiary.beats.MainActivity
import com.greendiary.beats.core.BeatsCoreHolder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.FfiRepeatMode

@OptIn(UnstableApi::class)
class BeatsPlaybackService : MediaSessionService() {
    private var mediaSession: MediaSession? = null
    private var player: RustBridgePlayer? = null
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate() {
        super.onCreate()
        BeatsCoreHolder.ensureInit(this)
        val bridgePlayer = RustBridgePlayer(Looper.getMainLooper())
        player = bridgePlayer

        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        mediaSession = MediaSession.Builder(this, bridgePlayer)
            .setSessionActivity(sessionActivity)
            .build()

        serviceScope.launch {
            BeatsCoreHolder.playback.collectLatest {
                bridgePlayer.notifyStateChanged()
            }
        }
        serviceScope.launch {
            BeatsCoreHolder.queue.collectLatest {
                bridgePlayer.notifyStateChanged()
            }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? =
        mediaSession

    override fun onDestroy() {
        if (BeatsCoreHolder.isReady) runCatching { BeatsCoreHolder.core.saveSession() }
        serviceScope.cancel()
        mediaSession?.release()
        mediaSession = null
        player = null
        super.onDestroy()
    }
}

@OptIn(UnstableApi::class)
private class RustBridgePlayer(looper: Looper) : SimpleBasePlayer(looper) {
    fun notifyStateChanged() {
        invalidateState()
    }

    override fun getState(): State {
        val snap = BeatsCoreHolder.playback.value
        val track = snap.currentTrack
        val availableCommands = Player.Commands.Builder()
            .addAll(
                Player.COMMAND_PLAY_PAUSE,
                Player.COMMAND_STOP,
                Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
                Player.COMMAND_SEEK_TO_NEXT,
                Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                Player.COMMAND_SEEK_TO_PREVIOUS,
                Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                Player.COMMAND_SET_SHUFFLE_MODE,
                Player.COMMAND_SET_REPEAT_MODE,
                Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
                Player.COMMAND_GET_METADATA,
            )
            .build()

        val repeat = when (snap.repeat) {
            FfiRepeatMode.OFF -> Player.REPEAT_MODE_OFF
            FfiRepeatMode.ALL -> Player.REPEAT_MODE_ALL
            FfiRepeatMode.ONE -> Player.REPEAT_MODE_ONE
        }

        val builder = State.Builder()
            .setAvailableCommands(availableCommands)
            .setPlayWhenReady(snap.isPlaying, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .setPlaybackState(if (track != null) Player.STATE_READY else Player.STATE_IDLE)
            .setRepeatMode(repeat)
            .setShuffleModeEnabled(snap.shuffle)

        if (track != null) {
            val artBytes = BeatsCoreHolder.getCoverBytes(track.id)
            val metaBuilder = MediaMetadata.Builder()
                .setTitle(track.title)
                .setArtist(track.artist)
                .setAlbumTitle(track.album)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
            if (artBytes != null && artBytes.isNotEmpty()) {
                metaBuilder.setArtworkData(artBytes, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
            }
            val item = MediaItemData.Builder(track.id.toString())
                .setMediaItem(
                    MediaItem.Builder()
                        .setMediaId(track.id.toString())
                        .setMediaMetadata(metaBuilder.build())
                        .build()
                )
                .setMediaMetadata(metaBuilder.build())
                .setDurationUs((track.durationSec * 1_000_000.0).toLong().coerceAtLeast(0L))
                .setIsSeekable(true)
                .build()
            builder
                .setPlaylist(listOf(item))
                .setCurrentMediaItemIndex(0)
                .setContentPositionMs((BeatsCoreHolder.positionSec.value * 1000.0).toLong().coerceAtLeast(0L))
        }
        return builder.build()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (playWhenReady) BeatsCoreHolder.play() else BeatsCoreHolder.pause()
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(
        mediaItemIndex: Int,
        positionMs: Long,
        seekCommand: @Player.Command Int,
    ): ListenableFuture<*> {
        when (seekCommand) {
            Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM ->
                BeatsCoreHolder.core.nextTrack()
            Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM ->
                BeatsCoreHolder.core.prevTrack()
            else ->
                BeatsCoreHolder.core.seekSec((positionMs.coerceAtLeast(0L)) / 1000.0)
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleStop(): ListenableFuture<*> {
        BeatsCoreHolder.pause()
        return Futures.immediateVoidFuture()
    }

    override fun handleSetRepeatMode(repeatMode: @Player.RepeatMode Int): ListenableFuture<*> {
        val mode = when (repeatMode) {
            Player.REPEAT_MODE_ALL -> FfiRepeatMode.ALL
            Player.REPEAT_MODE_ONE -> FfiRepeatMode.ONE
            else -> FfiRepeatMode.OFF
        }
        BeatsCoreHolder.core.setRepeat(mode)
        return Futures.immediateVoidFuture()
    }

    override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean): ListenableFuture<*> {
        BeatsCoreHolder.core.setShuffle(shuffleModeEnabled)
        return Futures.immediateVoidFuture()
    }
}
