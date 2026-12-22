package site.penultimate.insider

import android.app.Activity
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.compose.ContentFrame
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import uniffi.insider_core.Collection
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.SavedReel

@Composable
fun PlayerScreen(vm: PlayerViewModel = viewModel(), lib: LibraryViewModel = viewModel()) {
    val state by vm.state.collectAsStateWithLifecycle()
    val saved by lib.saved.collectAsStateWithLifecycle()
    val collections by lib.collections.collectAsStateWithLifecycle()
    val filter by lib.filter.collectAsStateWithLifecycle()
    val libMessage by lib.message.collectAsStateWithLifecycle()
    val warning by vm.warning.collectAsStateWithLifecycle()
    val link by vm.link.collectAsStateWithLifecycle()
    val downloads by lib.downloads.collectAsStateWithLifecycle()

    LifecycleEventEffect(Lifecycle.Event.ON_START) { vm.setForeground(true) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { vm.setForeground(false) }

    when (val s = state) {
        is UiState.Ready -> {
            BackHandler { vm.close() }
            // Deleting the file that is playing: load the post again, from the network.
            val reload = {
                if (s.reel.videoUrl.startsWith("file:")) vm.load(s.reel.url, external = true)
            }
            ReelScreen(s.reel, vm.reelPlayer.player, warning, lib, onFileRemoved = reload, onClose = vm::close)
        }
        UiState.Opening -> {
            BackHandler { vm.close() }
            OpeningScreen()
        }
        else -> HomeScreen(
            link = link,
            onLinkChange = vm::setLink,
            onPaste = { vm.setLink(it.trim()) },
            state = s,
            onGo = { vm.open(link) },
            saved = saved,
            collections = collections,
            filter = filter,
            message = libMessage,
            onDismissMessage = lib::dismissMessage,
            onFilter = lib::setFilter,
            onOpenSaved = { vm.open(it.url) },
            onRename = lib::renameCollection,
            onDeleteCollection = lib::deleteCollection,
            onRemoveFromCollection = lib::removeFromCollection,
            onUnsave = lib::unsave,
            downloads = downloads,
            onDownload = { lib.download(it.url, it.shortcode) },
            onCancelDownload = lib::cancelDownload,
            onRemoveDownload = lib::removeDownload,
            onSaveToGallery = lib::saveToGallery,
        )
    }
}

/** Shown while a link from another app is resolved: black, with a throbber (no home screen flash). */
@Composable
private fun OpeningScreen() {
    Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(color = Color.White)
    }
}

@Composable
private fun HomeScreen(
    link: String,
    onLinkChange: (String) -> Unit,
    onPaste: (String) -> Unit,
    state: UiState,
    onGo: () -> Unit,
    saved: List<SavedReel>,
    collections: List<Collection>,
    filter: Long?,
    message: String?,
    onDismissMessage: () -> Unit,
    onFilter: (Long?) -> Unit,
    onOpenSaved: (SavedReel) -> Unit,
    onRename: (Long, String) -> Unit,
    onDeleteCollection: (Long) -> Unit,
    onRemoveFromCollection: (String, Long) -> Unit,
    onUnsave: (String) -> Unit,
    downloads: Map<String, Int>,
    onDownload: (SavedReel) -> Unit,
    onCancelDownload: (String) -> Unit,
    onRemoveDownload: (String) -> Unit,
    onSaveToGallery: (String) -> Unit,
) {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val loading = state == UiState.Loading
    fun go() { if (link.isNotBlank() && !loading) onGo() }

    val hasLibrary = saved.isNotEmpty() || collections.isNotEmpty()
    LazyColumn(
        Modifier.fillMaxSize().systemBarsPadding().imePadding(),
        contentPadding = PaddingValues(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = if (hasLibrary) Arrangement.Top else Arrangement.Center,
    ) {
        item { Header(link, onLinkChange, onPaste, state, onGo, loading, ::go, clipboard, scope) }
        message?.let {
            item {
                Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.clickable(onClick = onDismissMessage))
            }
        }
        if (hasLibrary) {
            item {
                Spacer(Modifier.height(24.dp))
                Text("Saved", style = MaterialTheme.typography.titleMedium, modifier = Modifier.fillMaxWidth())
                Spacer(Modifier.height(8.dp))
                CollectionChips(collections, filter, onFilter, onRename, onDeleteCollection)
            }
            if (saved.isEmpty()) {
                item {
                    Text(
                        if (filter == null) "No saved reels yet." else "No reels in this collection.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 16.dp),
                    )
                }
            }
            items(saved, key = { it.shortcode }) { r ->
                SavedRow(
                    r, collections.firstOrNull { it.id == filter },
                    onOpen = { onOpenSaved(r) },
                    onRemoveFromCollection = { filter?.let { onRemoveFromCollection(r.shortcode, it) } },
                    onUnsave = { onUnsave(r.shortcode) },
                    percent = downloads[r.shortcode],
                    onDownload = { onDownload(r) },
                    onCancelDownload = { onCancelDownload(r.shortcode) },
                    onRemoveDownload = { onRemoveDownload(r.shortcode) },
                    onSaveToGallery = { onSaveToGallery(r.shortcode) },
                )
            }
        }
    }
}

@Composable
private fun Header(
    link: String,
    onLinkChange: (String) -> Unit,
    onPaste: (String) -> Unit,
    state: UiState,
    onGo: () -> Unit,
    loading: Boolean,
    go: () -> Unit,
    clipboard: androidx.compose.ui.platform.Clipboard,
    scope: kotlinx.coroutines.CoroutineScope,
) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Logo(Modifier.size(96.dp))
        Spacer(Modifier.height(16.dp))
        Text("InSider", style = MaterialTheme.typography.displaySmall)
        Text(
            "Watch public Instagram reels, photos and TikTok videos without logging in.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(32.dp))
        OutlinedTextField(
            value = link,
            onValueChange = onLinkChange,
            placeholder = { Text("Paste a reel or TikTok link") },
            singleLine = true,
            shape = RoundedCornerShape(50),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { go() }),
            trailingIcon = {
                if (link.isBlank()) {
                    TextButton(onClick = {
                        scope.launch {
                            clipboard.getClipEntry()?.clipData?.takeIf { it.itemCount > 0 }
                                ?.getItemAt(0)?.text?.toString()?.let(onPaste)
                        }
                    }) { Text("Paste") }
                } else {
                    IconButton(onClick = { go() }, enabled = !loading) {
                        Icon(Icons.Default.PlayArrow, contentDescription = "Play")
                    }
                }
            },
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(16.dp))
        when (state) {
            UiState.Loading -> CircularProgressIndicator()
            is UiState.Error -> {
                Text(state.message, color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center)
                TextButton(onClick = { go() }) { Text("Retry") }
            }
            else -> {}
        }
    }
}

/** App logo: a gradient rounded square with a play triangle. */
@Composable
private fun Logo(modifier: Modifier = Modifier) {
    Canvas(modifier) {
        drawRoundRect(
            brush = Brush.linearGradient(
                listOf(Color(0xFFFEDA77), Color(0xFFF58529), Color(0xFFDD2A7B), Color(0xFF8134AF)),
                start = Offset(0f, size.height), end = Offset(size.width, 0f),
            ),
            size = size,
            cornerRadius = CornerRadius(size.width * 0.28f),
        )
        val w = size.width
        val tri = Path().apply {
            moveTo(w * 0.40f, w * 0.30f)
            lineTo(w * 0.72f, w * 0.50f)
            lineTo(w * 0.40f, w * 0.70f)
            close()
        }
        drawPath(tri, Color.White)
    }
}

@androidx.annotation.OptIn(markerClass = [UnstableApi::class])
@Composable
private fun ReelScreen(
    reel: ReelInfo, player: Player, warning: String?, lib: LibraryViewModel,
    onFileRemoved: () -> Unit, onClose: () -> Unit,
) {
    var playing by remember { mutableStateOf(player.isPlaying) }
    var positionMs by remember { mutableLongStateOf(0L) }
    var durationMs by remember { mutableLongStateOf(0L) }
    var dragging by remember { mutableStateOf(false) }
    var liked by rememberSaveable { mutableStateOf(false) }
    var showVolume by remember { mutableStateOf(false) }
    var showSave by remember { mutableStateOf(false) }
    var showComments by remember { mutableStateOf(false) }
    var showMusic by remember { mutableStateOf(false) }
    var volume by remember { mutableFloatStateOf(player.volume) }
    val context = LocalContext.current
    val savedCodes by lib.savedCodes.collectAsStateWithLifecycle()
    val isSaved = reel.shortcode in savedCodes
    // A photo post has slides to swipe and nothing to play.
    val isPhotos = reel.slides.isNotEmpty()
    val pager = rememberPagerState { reel.slides.size }

    // The reel background is always black: keep status/nav bar icons light, restore afterwards.
    val view = LocalView.current
    DisposableEffect(view) {
        val window = (view.context as? Activity)?.window
        val controller = window?.let { WindowCompat.getInsetsController(it, view) }
        val prevStatus = controller?.isAppearanceLightStatusBars
        val prevNav = controller?.isAppearanceLightNavigationBars
        controller?.isAppearanceLightStatusBars = false
        controller?.isAppearanceLightNavigationBars = false
        onDispose {
            prevStatus?.let { controller.isAppearanceLightStatusBars = it }
            prevNav?.let { controller.isAppearanceLightNavigationBars = it }
        }
    }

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

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (isPhotos) {
            PhotoPager(reel.slides, pager, Modifier.fillMaxSize())
        } else {
            ContentFrame(
                player = player,
                modifier = Modifier.fillMaxSize(),
                contentScale = ContentScale.Fit,
            )
            // Tap anywhere on the video to pause / resume.
            Box(
                Modifier.fillMaxSize().clickable(
                    interactionSource = remember { MutableInteractionSource() }, indication = null,
                ) { togglePlayback(player) },
            )
            if (!playing) {
                Icon(
                    Icons.Default.PlayArrow, contentDescription = "Paused",
                    tint = Color.White.copy(alpha = 0.85f),
                    modifier = Modifier.align(Alignment.Center).size(72.dp)
                        .clip(CircleShape).background(Color.Black.copy(alpha = 0.35f)),
                )
            }
        }

        IconButton(
            onClick = onClose,
            modifier = Modifier.align(Alignment.TopEnd).statusBarsPadding().padding(8.dp)
                .background(Color.Black.copy(alpha = 0.4f), CircleShape),
        ) { Icon(Icons.Default.Close, contentDescription = "Close", tint = Color.White) }

        // Right-side actions.
        Column(
            Modifier.align(Alignment.CenterEnd).padding(end = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            ActionButton(onClick = { liked = !liked }, label = if (liked) "Unlike" else "Like") {
                Icon(
                    if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder, null,
                    tint = if (liked) Color(0xFFFF3B5C) else Color.White,
                )
            }
            if (reel.comments.isNotEmpty() || (reel.commentsCursor != null && reel.mediaId != null)) {
                ActionButton(onClick = { showComments = true }, label = "Comments") {
                    Icon(CommentIcon, null, tint = Color.White)
                }
            }
            if (!isPhotos) DownloadButton(reel, lib, onFileRemoved)
            ActionButton(onClick = { showSave = true }, label = "Save") {
                Icon(if (isSaved) BookmarkIcon else BookmarkBorderIcon, null, tint = Color.White)
            }
            ActionButton(onClick = {
                val send = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    // Share the canonical URL (tracking params stripped), not the pasted text.
                    putExtra(Intent.EXTRA_TEXT, reel.url)
                }
                context.startActivity(Intent.createChooser(send, null))
            }, label = "Share") { Icon(Icons.Default.Share, null, tint = Color.White) }
            if (!isPhotos) {
                if (showVolume) {
                    // Vertical slider: a horizontal one rotated by -90°, laid out with swapped size.
                    Box(Modifier.height(140.dp).width(40.dp), contentAlignment = Alignment.Center) {
                        Slider(
                            value = volume,
                            onValueChange = { volume = it; player.volume = it },
                            modifier = Modifier.requiredWidth(140.dp).rotate(-90f),
                        )
                    }
                }
                ActionButton(onClick = { showVolume = !showVolume }, label = "Volume") {
                    Icon(if (volume <= 0f) MuteIcon else VolumeIcon, null, tint = Color.White)
                }
            }
        }

        // Bottom: info, warning and seek bar.
        Column(
            Modifier.align(Alignment.BottomStart).fillMaxWidth().navigationBarsPadding()
                .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.7f))))
                .padding(start = 16.dp, end = 8.dp, top = 32.dp, bottom = 8.dp),
        ) {
            warning?.let {
                Text(it, color = MaterialTheme.colorScheme.errorContainer, modifier = Modifier.padding(end = 64.dp))
            }
            Row(verticalAlignment = Alignment.Bottom) {
                Column(Modifier.weight(1f).padding(end = 8.dp)) {
                    reel.author?.let { Text(it, style = MaterialTheme.typography.titleMedium, color = Color.White) }
                    reel.caption?.let {
                        Text(it, color = Color.White, maxLines = 3, overflow = TextOverflow.Ellipsis)
                    }
                }
                // Lower right, beside the title: what song this is.
                reel.music?.let {
                    ActionButton(onClick = { showMusic = true }, label = "Music: ${it.title}") {
                        Icon(MusicIcon, null, tint = Color.White)
                    }
                }
            }
            if (isPhotos) {
                Text(
                    "${pager.currentPage + 1} / ${reel.slides.size}",
                    color = Color.White, style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(end = 64.dp, bottom = 8.dp),
                )
            } else {
                Text(
                    "${formatTime(positionMs)} / ${formatTime(durationMs)}",
                    color = Color.White, style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(end = 64.dp),
                )
                Slider(
                    value = positionMs.toFloat(),
                    onValueChange = { dragging = true; positionMs = it.toLong() },
                    onValueChangeFinished = { player.seekTo(positionMs); dragging = false },
                    valueRange = 0f..durationMs.coerceAtLeast(1L).toFloat(),
                    // Keep clear of the action column on the right.
                    modifier = Modifier.fillMaxWidth().padding(end = 64.dp),
                )
            }
        }
        reel.music?.let { if (showMusic) MusicSheet(it, onDismiss = { showMusic = false }) }
        if (showComments) CommentsSheet(reel, onDismiss = { showComments = false })
        if (showSave) SaveSheet(reel, lib, onRemoved = onFileRemoved, onDismiss = { showSave = false })
    }
}

/** Starts a download; shows its progress; once downloaded, offers what to do with the file. */
@Composable
private fun DownloadButton(reel: ReelInfo, lib: LibraryViewModel, onFileRemoved: () -> Unit) {
    val downloads by lib.downloads.collectAsStateWithLifecycle()
    val downloadedCodes by lib.downloaded.collectAsStateWithLifecycle()
    val percent = downloads[reel.shortcode]
    val downloaded = reel.shortcode in downloadedCodes
    var menu by remember { mutableStateOf(false) }
    Box {
        ActionButton(
            onClick = {
                if (percent == null && !downloaded) lib.download(reel.url, reel.shortcode) else menu = true
            },
            label = when {
                percent != null -> "Downloading $percent%"
                downloaded -> "Downloaded"
                else -> "Download"
            },
        ) {
            when {
                percent == 0 -> CircularProgressIndicator(Modifier.size(24.dp), color = Color.White)
                percent != null -> CircularProgressIndicator(
                    progress = { percent / 100f }, modifier = Modifier.size(24.dp), color = Color.White,
                )
                downloaded -> Icon(Icons.Default.Check, null, tint = Color.White)
                else -> Icon(DownloadIcon, null, tint = Color.White)
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            DownloadMenuItems(
                downloaded = downloaded, percent = percent, close = { menu = false },
                onDownload = { lib.download(reel.url, reel.shortcode) },
                onCancel = { lib.cancelDownload(reel.shortcode) },
                onRemove = { lib.removeDownload(reel.shortcode, onFileRemoved) },
                onGallery = { lib.saveToGallery(reel.shortcode) },
            )
        }
    }
}

@Composable
private fun ActionButton(onClick: () -> Unit, label: String, icon: @Composable () -> Unit) {
    IconButton(
        onClick = onClick,
        modifier = Modifier.size(48.dp).background(Color.Black.copy(alpha = 0.4f), CircleShape)
            .semantics { contentDescription = label },
    ) { icon() }
}

private val VolumeIcon: ImageVector = ImageVector.Builder(
    "Volume", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
        moveTo(3f, 9f); horizontalLineToRelative(4f); lineToRelative(5f, -5f); verticalLineToRelative(16f)
        lineToRelative(-5f, -5f); horizontalLineTo(3f); close()
        moveTo(16.5f, 12f); curveToRelative(0f, -1.77f, -1.02f, -3.29f, -2.5f, -4.03f)
        verticalLineToRelative(8.05f); curveToRelative(1.48f, -0.73f, 2.5f, -2.25f, 2.5f, -4.02f); close()
        moveTo(14f, 3.23f); verticalLineToRelative(2.06f); curveToRelative(2.89f, 0.86f, 5f, 3.54f, 5f, 6.71f)
        reflectiveCurveToRelative(-2.11f, 5.85f, -5f, 6.71f); verticalLineToRelative(2.06f)
        curveToRelative(4.01f, -0.91f, 7f, -4.49f, 7f, -8.77f); reflectiveCurveToRelative(-2.99f, -7.86f, -7f, -8.77f); close()
    }
}.build()

private val MuteIcon: ImageVector = ImageVector.Builder(
    "Mute", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
        moveTo(3f, 9f); horizontalLineToRelative(4f); lineToRelative(5f, -5f); verticalLineToRelative(16f)
        lineToRelative(-5f, -5f); horizontalLineTo(3f); close()
        moveTo(16.3f, 9.7f); lineToRelative(1.4f, -1.4f); lineToRelative(2.3f, 2.3f); lineToRelative(2.3f, -2.3f)
        lineToRelative(1.4f, 1.4f); lineToRelative(-2.3f, 2.3f); lineToRelative(2.3f, 2.3f); lineToRelative(-1.4f, 1.4f)
        lineToRelative(-2.3f, -2.3f); lineToRelative(-2.3f, 2.3f); lineToRelative(-1.4f, -1.4f)
        lineToRelative(2.3f, -2.3f); close()
    }
}.build()

/** Tap action: pause when playing; resume when paused; restart from the beginning when finished. */
internal fun togglePlayback(player: Player) {
    when {
        player.isPlaying -> player.pause()
        player.playbackState == Player.STATE_ENDED -> { player.seekToDefaultPosition(); player.play() }
        else -> player.play()
    }
}

internal fun formatTime(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return String.format(Locale.ROOT, "%d:%02d", s / 60, s % 60)
}
