package site.penultimate.insider

import android.content.Context
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import kotlin.math.abs

/** Allowed difference between the played and the advertised length. */
internal const val DURATION_TOLERANCE_MS = 500L

/** Warning text when the played length does not match the advertised one, else null. */
internal fun durationWarning(actualMs: Long, advertisedMs: Long): String? =
    if (actualMs != C.TIME_UNSET && abs(actualMs - advertisedMs) > DURATION_TOLERANCE_MS) {
        "Video is $actualMs ms but $advertisedMs ms was advertised; " +
            "it may be cut short or ask you to log in."
    } else null

/**
 * Owns the ExoPlayer so it survives rotation (it lives in the ViewModel).
 * Logged-out streams may be cut short or carry a login prompt, so once the player is
 * ready its length is checked against the page's (Rust checks the file header too).
 */
class ReelPlayer(private val context: Context, private val onWarning: (String) -> Unit) {
    val player: ExoPlayer = ExoPlayer.Builder(context)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(C.USAGE_MEDIA)
                .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
                .build(),
            /* handleAudioFocus = */ true,
        )
        .setHandleAudioBecomingNoisy(true)
        .build()
    private var advertisedMs: Long? = null

    private val listener = object : Player.Listener {
        override fun onPlaybackStateChanged(state: Int) {
            val advertised = advertisedMs ?: return
            if (state != Player.STATE_READY || player.duration == C.TIME_UNSET) return
            // Check once per loaded media: later READY events (seek, rebuffer) must not
            // pause the video again after the user chose to keep watching.
            advertisedMs = null
            durationWarning(player.duration, advertised)?.let {
                player.pause()
                onWarning(it)
            }
        }
    }

    init { player.addListener(listener) }

    /**
     * Loads the video (an HTTPS or file URI), sending [headers] with the requests;
     * starts playing only if [autoplay] (the app is on screen).
     */
    @androidx.annotation.OptIn(markerClass = [UnstableApi::class])
    fun play(videoUrl: String, headers: Map<String, String>, advertisedDurationMs: Long?, autoplay: Boolean) {
        advertisedMs = advertisedDurationMs
        val http = DefaultHttpDataSource.Factory().setDefaultRequestProperties(headers)
        player.setMediaSource(
            DefaultMediaSourceFactory(DefaultDataSource.Factory(context, http))
                .createMediaSource(MediaItem.fromUri(videoUrl)),
        )
        player.prepare()
        player.playWhenReady = autoplay
    }

    fun pause() { player.pause() }

    /** Stops buffering and drops the media, so a late "ready" cannot raise a warning. */
    fun stop() {
        advertisedMs = null
        player.stop()
        player.clearMediaItems()
    }

    fun release() {
        player.removeListener(listener)
        player.release()
    }
}
