package site.penultimate.insider

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.compose.PlayerSurface
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import uniffi.insider_core.ReelInfo

@Composable
fun PlayerScreen(vm: PlayerViewModel = viewModel()) {
    val state by vm.state.collectAsStateWithLifecycle()
    val warning by vm.warning.collectAsStateWithLifecycle()
    var link by rememberSaveable { mutableStateOf("") }
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()

    LifecycleEventEffect(Lifecycle.Event.ON_START) { vm.setForeground(true) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { vm.setForeground(false) }

    Column(
        Modifier.fillMaxSize().systemBarsPadding().padding(16.dp).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        OutlinedTextField(
            value = link,
            onValueChange = { link = it },
            label = { Text("Reel link") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = {
                scope.launch {
                    clipboard.getClipEntry()?.clipData?.takeIf { it.itemCount > 0 }
                        ?.getItemAt(0)?.text?.toString()?.let { link = it.trim() }
                }
            }) { Text("Paste") }
            Button(onClick = { vm.load(link) }, enabled = link.isNotBlank() && state != UiState.Loading) {
                Text("Play")
            }
        }
        when (val s = state) {
            UiState.Idle -> Text("Paste an Instagram reel link to play it.")
            UiState.Loading -> CircularProgressIndicator(Modifier.align(Alignment.CenterHorizontally))
            is UiState.Error -> {
                Text(s.message, color = MaterialTheme.colorScheme.error)
                TextButton(onClick = { vm.load(link) }) { Text("Retry") }
            }
            is UiState.Ready -> {
                warning?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                ReelView(s.reel, vm.reelPlayer.player)
            }
        }
    }
}

@androidx.annotation.OptIn(markerClass = [UnstableApi::class])
@Composable
private fun ReelView(reel: ReelInfo, player: Player) {
    var playing by remember { mutableStateOf(player.isPlaying) }
    var positionMs by remember { mutableLongStateOf(0L) }
    var durationMs by remember { mutableLongStateOf(0L) }
    var dragging by remember { mutableStateOf(false) }

    DisposableEffect(player) {
        val l = object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) { playing = isPlaying }
        }
        player.addListener(l)
        onDispose { player.removeListener(l) }
    }
    // Poll only while the screen is started; keep polling only while playing.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(player, playing) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            do {
                if (!dragging) positionMs = player.currentPosition
                durationMs = player.duration.takeIf { it > 0 } ?: reel.durationMs?.toLong() ?: 0L
                if (playing) delay(250)
            } while (playing)
        }
    }

    PlayerSurface(
        player = player,
        modifier = Modifier.fillMaxWidth().aspectRatio(9f / 16f)
            .clickable { if (player.isPlaying) player.pause() else player.play() },
    )
    Row(verticalAlignment = Alignment.CenterVertically) {
        TextButton(onClick = { if (playing) player.pause() else player.play() }) {
            Text(if (playing) "Pause" else "Play")
        }
        Slider(
            value = positionMs.toFloat(),
            onValueChange = { dragging = true; positionMs = it.toLong() },
            onValueChangeFinished = { player.seekTo(positionMs); dragging = false },
            valueRange = 0f..durationMs.coerceAtLeast(1L).toFloat(),
            modifier = Modifier.weight(1f),
        )
        Text("${formatTime(positionMs)} / ${formatTime(durationMs)}")
    }
    reel.author?.let { Text(it, style = MaterialTheme.typography.titleMedium) }
    reel.caption?.let { Text(it) }
}

internal fun formatTime(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return String.format(Locale.ROOT, "%d:%02d", s / 60, s % 60)
}
