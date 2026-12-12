package site.penultimate.insider

import android.content.Context
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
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
class ReelPlayer(context: Context, private val onWarning: (String) -> Unit) {
    val player: ExoPlayer = ExoPlayer.Builder(context).build()
    private var advertisedMs: Long? = null

    private val listener = object : Player.Listener {
        override fun onPlaybackStateChanged(state: Int) {
            val advertised = advertisedMs ?: return
            if (state != Player.STATE_READY) return
            durationWarning(player.duration, advertised)?.let {
                player.pause()
                onWarning(it)
            }
        }
    }

    init { player.addListener(listener) }

    fun play(videoUrl: String, advertisedDurationMs: Long?) {
        advertisedMs = advertisedDurationMs
        player.setMediaItem(MediaItem.fromUri(videoUrl))
        player.prepare()
        player.playWhenReady = true
    }

    fun pause() { player.pause() }

    fun release() {
        player.removeListener(listener)
        player.release()
    }
}
