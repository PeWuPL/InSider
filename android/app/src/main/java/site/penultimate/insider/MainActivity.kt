package site.penultimate.insider

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.compose.PlayerSurface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.abs
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.fetchReel

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { MaterialTheme { Screen() } }
    }
}

@Composable
private fun Screen() {
    val context = LocalContext.current
    var reel by remember { mutableStateOf<ReelInfo?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    // Stub: Rust validates the URL and returns a sample video.
    LaunchedEffect(Unit) {
        runCatching {
            withContext(Dispatchers.IO) { fetchReel("https://www.instagram.com/reel/STUB123/") }
        }.onSuccess { reel = it }.onFailure { error = it.message }
    }

    val player = remember { ExoPlayer.Builder(context).build() }
    DisposableEffect(Unit) { onDispose { player.release() } }
    // Logged-out streams may be cut short or carry a login prompt: the length the
    // player reports must match the length the page advertised (Rust checks the file
    // header too; this checks what is actually being played).
    var durationWarning by remember { mutableStateOf<String?>(null) }
    DisposableEffect(player, reel) {
        val listener = object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                val advertised = reel?.durationMs?.toLong() ?: return
                val actual = player.duration
                if (state == Player.STATE_READY && actual != C.TIME_UNSET &&
                    abs(actual - advertised) > 500
                ) {
                    player.pause()
                    durationWarning = "Video is ${actual} ms but ${advertised} ms was advertised; " +
                        "it may be cut short or ask you to log in."
                }
            }
        }
        player.addListener(listener)
        onDispose { player.removeListener(listener) }
    }
    LaunchedEffect(reel) {
        reel?.let {
            player.setMediaItem(MediaItem.fromUri(it.videoUrl))
            player.prepare()
            player.playWhenReady = true
        }
    }

    Column(Modifier.fillMaxSize()) {
        Text(error ?: durationWarning ?: reel?.let { "Reel ${it.shortcode}" } ?: "Loading…")
        PlayerSurface(player = player, modifier = Modifier.fillMaxSize())
    }
}
