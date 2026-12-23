package site.penultimate.insider

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.clickable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import java.io.File
import uniffi.insider_core.Collection
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.SavedReel

/** Bottom sheet of the player: save the reel and pick its collections. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SaveSheet(reel: ReelInfo, lib: LibraryViewModel, onRemoved: () -> Unit, onDismiss: () -> Unit) {
    val collections by lib.collections.collectAsState()
    val message by lib.message.collectAsState()
    var saved by remember { mutableStateOf(false) }
    var selected by remember { mutableStateOf(emptySet<Long>()) }
    var loaded by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }

    LaunchedEffect(reel.shortcode) {
        lib.dismissMessage()
        lib.membershipsOf(reel.shortcode)?.let { (isSaved, ids) ->
            saved = isSaved; selected = ids; loaded = true
        }
    }

    ModalBottomSheet(onDismissRequest = { lib.dismissMessage(); onDismiss() }) {
        Column(Modifier.padding(horizontal = 24.dp).padding(bottom = 24.dp).navigationBarsPadding()) {
            Text("Save reel", style = MaterialTheme.typography.titleLarge)
            Text(
                "Saved reels appear on the home screen. Collections are optional.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            collections.forEach { c ->
                val checked = c.id in selected
                Row(
                    Modifier.fillMaxWidth().clickable(enabled = loaded) {
                        selected = if (checked) selected - c.id else selected + c.id
                    },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(checked = checked, onCheckedChange = null, enabled = loaded)
                    Spacer(Modifier.width(12.dp))
                    Text(c.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${c.reelCount}", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            OutlinedTextField(
                value = newName,
                onValueChange = { newName = it },
                placeholder = { Text("New collection") },
                singleLine = true,
                trailingIcon = {
                    IconButton(
                        enabled = newName.isNotBlank(),
                        onClick = {
                            lib.createCollection(newName) { id -> selected = selected + id; newName = "" }
                        },
                    ) { Icon(Icons.Default.Add, contentDescription = "Create collection") }
                },
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
            )
            message?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 8.dp)) }
            Spacer(Modifier.height(16.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                if (saved) {
                    OutlinedButton(onClick = { lib.unsave(reel.shortcode, onRemoved); onDismiss() }) { Text("Remove") }
                }
                Button(
                    enabled = loaded,
                    onClick = { lib.saveTo(reel, selected); onDismiss() },
                    modifier = Modifier.weight(1f),
                ) { Text(if (saved) "Update" else "Save") }
            }
        }
    }
}

/** Collection chips (All + one per collection) with rename/delete for the selected collection. */
@Composable
internal fun CollectionChips(
    collections: List<Collection>,
    filter: Long?,
    onFilter: (Long?) -> Unit,
    onRename: (Long, String) -> Unit,
    onDelete: (Long) -> Unit,
) {
    var renaming by remember { mutableStateOf<Collection?>(null) }
    var deleting by remember { mutableStateOf<Collection?>(null) }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        item { FilterChip(selected = filter == null, onClick = { onFilter(null) }, label = { Text("All") }) }
        items(collections, key = { it.id }) { c ->
            FilterChip(
                selected = filter == c.id,
                onClick = { onFilter(c.id) },
                label = { Text("${c.name} (${c.reelCount})", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            )
        }
    }
    collections.firstOrNull { it.id == filter }?.let { c ->
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            TextButton(onClick = { renaming = c }) { Text("Rename") }
            TextButton(onClick = { deleting = c }) { Text("Delete collection") }
        }
    }
    renaming?.let { c ->
        var name by remember(c.id) { mutableStateOf(c.name) }
        AlertDialog(
            onDismissRequest = { renaming = null },
            title = { Text("Rename collection") },
            text = { OutlinedTextField(name, { name = it }, singleLine = true) },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = { onRename(c.id, name); renaming = null }) { Text("Rename") }
            },
            dismissButton = { TextButton(onClick = { renaming = null }) { Text("Cancel") } },
        )
    }
    deleting?.let { c ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete \"${c.name}\"?") },
            text = { Text("The reels in it stay saved.") },
            confirmButton = { TextButton(onClick = { onDelete(c.id); deleting = null }) { Text("Delete") } },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text("Cancel") } },
        )
    }
}

/** One saved reel: thumbnail, author, caption and a menu. Tapping plays it. */
@Composable
internal fun SavedRow(
    reel: SavedReel,
    collection: Collection?,
    onOpen: () -> Unit,
    onRemoveFromCollection: () -> Unit,
    onUnsave: () -> Unit,
    percent: Int?,
    onDownload: () -> Unit,
    onCancelDownload: () -> Unit,
    onRemoveDownload: () -> Unit,
    onSaveToGallery: () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(onClick = onOpen).padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(width = 56.dp, height = 72.dp).clip(RoundedCornerShape(8.dp))) {
            AsyncImage(
                model = reel.localThumbnail?.let(::File) ?: reel.thumbnailUrl, contentDescription = null,
                contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize(),
            )
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(reel.author ?: "Reel", style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            reel.caption?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            val status = when {
                percent != null -> "Downloading $percent%"
                reel.localPath != null -> "Downloaded"
                else -> null
            }
            status?.let {
                Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
            }
        }
        Box {
            IconButton(onClick = { menu = true }) { Icon(Icons.Default.MoreVert, contentDescription = "More") }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                // Photos cannot be downloaded; a file or a running download can still be managed.
                if (!reel.isPhotos || reel.localPath != null || percent != null) {
                    DownloadMenuItems(
                        downloaded = reel.localPath != null, percent = percent, close = { menu = false },
                        onDownload = onDownload, onCancel = onCancelDownload,
                        onRemove = onRemoveDownload, onGallery = onSaveToGallery,
                    )
                }
                if (collection != null) {
                    DropdownMenuItem(
                        text = { Text("Remove from ${collection.name}") },
                        onClick = { menu = false; onRemoveFromCollection() },
                    )
                }
                DropdownMenuItem(text = { Text("Remove from saved") }, onClick = { menu = false; onUnsave() })
            }
        }
    }
}

/** Bookmark glyph (material-icons-core has none). */
internal val BookmarkIcon: ImageVector = ImageVector.Builder(
    "Bookmark", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
        moveTo(17f, 3f); horizontalLineTo(7f); curveToRelative(-1.1f, 0f, -1.99f, 0.9f, -1.99f, 2f)
        lineTo(5f, 21f); lineToRelative(7f, -3f); lineToRelative(7f, 3f); verticalLineTo(5f)
        curveToRelative(0f, -1.1f, -0.9f, -2f, -2f, -2f); close()
    }
}.build()

/** Outlined bookmark glyph: shown when the reel is not saved anywhere. */
internal val BookmarkBorderIcon: ImageVector = ImageVector.Builder(
    "BookmarkBorder", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.EvenOdd) {
        moveTo(17f, 3f); horizontalLineTo(7f); curveToRelative(-1.1f, 0f, -1.99f, 0.9f, -1.99f, 2f)
        lineTo(5f, 21f); lineToRelative(7f, -3f); lineToRelative(7f, 3f); verticalLineTo(5f)
        curveToRelative(0f, -1.1f, -0.9f, -2f, -2f, -2f); close()
        moveTo(17f, 18f); lineToRelative(-5f, -2.18f); lineTo(7f, 18f); verticalLineTo(5f)
        horizontalLineToRelative(10f); close()
    }
}.build()
