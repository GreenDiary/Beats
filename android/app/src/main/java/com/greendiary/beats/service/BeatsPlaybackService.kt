package com.greendiary.beats.service

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat
import android.os.Looper
import android.os.Process
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.greendiary.beats.MainActivity
import com.greendiary.beats.R
import com.greendiary.beats.core.BeatsCoreHolder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import uniffi.beats_android_ffi.FfiRepeatMode

/**
 * Media3 foreground playback service bridging the Rust Oboe audio engine into Android's
 * system media notification, lock-screen controls, seek bar, and Bluetooth AVRCP / headset buttons.
 */
@OptIn(UnstableApi::class)
class BeatsPlaybackService : MediaSessionService() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var mediaSession: MediaSession? = null
    private var bridgePlayer: RustBridgePlayer? = null

    companion object {
        const val ACTION_REFRESH_NOTIFICATION = "com.greendiary.beats.action.REFRESH_NOTIFICATION"
        private const val EXTRA_EXPECT_FOREGROUND = "com.greendiary.beats.extra.EXPECT_FOREGROUND"

        @Volatile
        private var activeInstance: BeatsPlaybackService? = null

        /**
         * Ensures the MediaSession service and system media notification are active and synced
         * with Rust playback state (e.g. when resuming after a phone call or keeping a paused
         * notification alive across Recents swipe).
         */
        fun ensureNotificationActive(context: Context, isPlaying: Boolean) {
            val inst = activeInstance
            if (inst != null) {
                inst.refreshNotificationNow(startInForegroundRequired = isPlaying)
                return
            }
            val hasTrack = BeatsCoreHolder.playback.value.currentTrack != null
            val useForegroundStart = isPlaying && hasTrack
            val intent = Intent(context, BeatsPlaybackService::class.java).apply {
                action = ACTION_REFRESH_NOTIFICATION
                putExtra(EXTRA_EXPECT_FOREGROUND, useForegroundStart)
            }
            if (useForegroundStart) {
                runCatching { ContextCompat.startForegroundService(context, intent) }
                    .onFailure { runCatching { context.startService(intent) } }
            } else if (hasTrack) {
                runCatching { context.startService(intent) }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        activeInstance = this
        BeatsCoreHolder.ensureInitAsync(applicationContext)

        val notificationProvider = DefaultMediaNotificationProvider.Builder(this).build().apply {
            setSmallIcon(R.drawable.ic_beats_notification)
        }
        setMediaNotificationProvider(notificationProvider)

        val player = RustBridgePlayer(Looper.getMainLooper())
        bridgePlayer = player

        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val sessionCallback = object : MediaSession.Callback {
            override fun onConnect(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
            ): MediaSession.ConnectionResult {
                val isTrusted = controller.packageName == packageName ||
                    controller.uid == Process.SYSTEM_UID ||
                    session.isMediaNotificationController(controller) ||
                    session.isAutoCompanionController(controller)
                return if (isTrusted) {
                    MediaSession.ConnectionResult.AcceptedResultBuilder(session).build()
                } else {
                    val restrictedCommands = Player.Commands.Builder()
                        .addAll(
                            Player.COMMAND_PLAY_PAUSE,
                            Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
                            Player.COMMAND_SEEK_TO_NEXT,
                            Player.COMMAND_SEEK_TO_PREVIOUS,
                            Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                            Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                            Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
                            Player.COMMAND_GET_METADATA,
                            Player.COMMAND_GET_TIMELINE,
                        )
                        .build()
                    MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                        .setAvailablePlayerCommands(restrictedCommands)
                        .build()
                }
            }
        }

        mediaSession = MediaSession.Builder(this, player)
            .setId("beats_main_session")
            .setSessionActivity(sessionActivity)
            .setCallback(sessionCallback)
            .build()

        serviceScope.launch {
            BeatsCoreHolder.playback.collectLatest {
                player.refreshFromCore()
            }
        }
        serviceScope.launch {
            BeatsCoreHolder.artVersion.collectLatest {
                player.refreshFromCore()
            }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = mediaSession

    fun refreshNotificationNow(startInForegroundRequired: Boolean) {
        serviceScope.launch {
            bridgePlayer?.refreshFromCore()
            mediaSession?.let { session ->
                runCatching { onUpdateNotification(session, startInForegroundRequired) }
            }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val result = super.onStartCommand(intent, flags, startId)
        if (intent?.action == ACTION_REFRESH_NOTIFICATION) {
            val expectFg = intent.getBooleanExtra(EXTRA_EXPECT_FOREGROUND, false)
            val snap = BeatsCoreHolder.playback.value
            if (snap.currentTrack != null) {
                refreshNotificationNow(startInForegroundRequired = snap.isPlaying || expectFg)
            } else if (expectFg) {
                stopSelf()
            }
        }
        return result
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (BeatsCoreHolder.isReady) {
            BeatsCoreHolder.saveSessionAsync()
        }
        val snap = BeatsCoreHolder.playback.value
        if (snap.currentTrack == null) {
            stopSelf()
            super.onTaskRemoved(rootIntent)
        } else {
            // Keep MediaSession + media notification persistent even when swiped from Recents
            // while paused (Spotify-like behavior); do NOT call super.onTaskRemoved() because
            // Media3's default tears down the service and clears the notification when paused.
            refreshNotificationNow(startInForegroundRequired = snap.isPlaying)
        }
    }

    override fun onDestroy() {
        if (activeInstance === this) {
            activeInstance = null
        }
        serviceScope.cancel()
        mediaSession?.run {
            player.release()
            release()
        }
        mediaSession = null
        bridgePlayer = null
        super.onDestroy()
    }

    private inner class RustBridgePlayer(looper: Looper) : SimpleBasePlayer(looper) {
        private val livePositionSupplier = PositionSupplier {
            (BeatsCoreHolder.positionSec.value * 1000.0).toLong().coerceAtLeast(0L)
        }

        fun refreshFromCore() {
            invalidateState()
        }

        override fun getState(): State {
            val snap = BeatsCoreHolder.playback.value
            val track = snap.currentTrack
            val commands = Player.Commands.Builder()
                .addAll(
                    Player.COMMAND_PLAY_PAUSE,
                    Player.COMMAND_STOP,
                    Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
                    Player.COMMAND_SEEK_TO_NEXT,
                    Player.COMMAND_SEEK_TO_PREVIOUS,
                    Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                    Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                    Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
                    Player.COMMAND_GET_METADATA,
                    Player.COMMAND_GET_TIMELINE,
                    Player.COMMAND_SET_SHUFFLE_MODE,
                    Player.COMMAND_SET_REPEAT_MODE,
                )
                .build()

            val builder = State.Builder()
                .setAvailableCommands(commands)
                .setPlayWhenReady(snap.isPlaying, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
                .setPlaybackState(if (track != null) Player.STATE_READY else Player.STATE_IDLE)
                .setShuffleModeEnabled(snap.shuffle)
                .setRepeatMode(
                    when (snap.repeat) {
                        FfiRepeatMode.ONE -> Player.REPEAT_MODE_ONE
                        FfiRepeatMode.ALL -> Player.REPEAT_MODE_ALL
                        FfiRepeatMode.OFF -> Player.REPEAT_MODE_OFF
                    }
                )
                .setContentPositionMs(livePositionSupplier)

            if (track != null) {
                val artBytes = BeatsCoreHolder.getCoverBytesForNotification(track.id)
                val metaBuilder = MediaMetadata.Builder()
                    .setTitle(track.title.ifBlank { "Untitled" })
                    .setArtist(track.artist.ifBlank { "Unknown Artist" })
                    .setAlbumTitle(track.album)
                if (artBytes != null && artBytes.isNotEmpty()) {
                    metaBuilder.setArtworkData(artBytes, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
                }
                val metadata = metaBuilder.build()

                val durationUs = (snap.durationSec.coerceAtLeast(0.0) * 1_000_000.0).toLong()
                val itemData = MediaItemData.Builder(track.id)
                    .setMediaItem(
                        MediaItem.Builder()
                            .setMediaId(track.id.toString())
                            .setMediaMetadata(metadata)
                            .build()
                    )
                    .setMediaMetadata(metadata)
                    .setDurationUs(if (durationUs > 0L) durationUs else androidx.media3.common.C.TIME_UNSET)
                    .setIsSeekable(true)
                    .build()

                builder
                    .setPlaylist(listOf(itemData))
                    .setCurrentMediaItemIndex(0)
            }
            return builder.build()
        }

        override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
            if (playWhenReady) BeatsCoreHolder.play() else BeatsCoreHolder.pause()
            return Futures.immediateVoidFuture()
        }

        override fun handleStop(): ListenableFuture<*> {
            BeatsCoreHolder.pause()
            return Futures.immediateVoidFuture()
        }

        override fun handleSeek(
            mediaItemIndex: Int,
            positionMs: Long,
            seekCommand: Int,
        ): ListenableFuture<*> {
            when (seekCommand) {
                Player.COMMAND_SEEK_TO_NEXT,
                Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> BeatsCoreHolder.nextTrack()
                Player.COMMAND_SEEK_TO_PREVIOUS,
                Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> BeatsCoreHolder.prevTrack()
                else -> {
                    if (positionMs >= 0L) {
                        BeatsCoreHolder.seekSec(positionMs / 1000.0)
                    }
                }
            }
            return Futures.immediateVoidFuture()
        }

        override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean): ListenableFuture<*> {
            if (BeatsCoreHolder.isReady) {
                BeatsCoreHolder.runCoreWrite("Service") { core -> core.setShuffle(shuffleModeEnabled) }
            }
            return Futures.immediateVoidFuture()
        }

        override fun handleSetRepeatMode(repeatMode: Int): ListenableFuture<*> {
            if (BeatsCoreHolder.isReady) {
                val mode = when (repeatMode) {
                    Player.REPEAT_MODE_ONE -> FfiRepeatMode.ONE
                    Player.REPEAT_MODE_ALL -> FfiRepeatMode.ALL
                    else -> FfiRepeatMode.OFF
                }
                BeatsCoreHolder.runCoreWrite("Service") { core -> core.setRepeat(mode) }
            }
            return Futures.immediateVoidFuture()
        }
    }
}
