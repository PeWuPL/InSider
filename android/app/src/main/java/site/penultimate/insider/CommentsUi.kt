package site.penultimate.insider

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import uniffi.insider_core.Comment
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.insider_core.ReelInfo
import uniffi.insider_core.fetchMoreComments

/** Compact age such as "now", "5m", "3h", "2d", "4w", "1y" (UTC-independent). */
internal fun formatAge(createdAtSec: Long, nowSec: Long): String {
    val d = (nowSec - createdAtSec).coerceAtLeast(0)
    return when {
        d < 60 -> "now"
        d < 3_600 -> "${d / 60}m"
        d < 86_400 -> "${d / 3_600}h"
        d < 7 * 86_400 -> "${d / 86_400}d"
        d < 365 * 86_400 -> "${d / (7 * 86_400)}w"
        else -> "${d / (365 * 86_400)}y"
    }
}

/** Header line: the total when the page reported one, and how many are shown. */
internal fun commentsSummary(shown: Int, total: Long?): String = when {
    total == null || total <= shown -> if (shown == 1) "1 comment" else "$shown comments"
    else -> "Showing $shown of $total comments"
}

/**
 * Appends a page to the list, dropping comments already shown (new ones can shift the
 * pages). Matches by comment id; entries without one are always kept, so identical
 * texts from different people are never merged.
 */
internal fun mergeComments(shown: List<Comment>, page: List<Comment>): List<Comment> {
    val seen = shown.mapNotNull { it.id }.toHashSet()
    return shown + page.filter { it.id == null || seen.add(it.id!!) }
}

/**
 * The cursor to continue from after the page loaded at [after], or null at the end of the
 * list. A page of comments that were all shown already ends it, so "Load more" cannot
 * repeat; a page with no text comments at all (stickers, images) does not.
 */
internal fun cursorAfter(after: String, next: String?, received: Int, added: Int): String? =
    next?.takeIf { it != after && (received == 0 || added > 0) }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun CommentsSheet(reel: ReelInfo, onDismiss: () -> Unit) {
    val now = remember { System.currentTimeMillis() / 1000 }
    var comments by remember { mutableStateOf(reel.comments) }
    var cursor by remember { mutableStateOf(reel.commentsCursor) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val mediaId = reel.mediaId

    fun loadMore() {
        val after = cursor ?: return
        val id = mediaId ?: return
        if (loading) return
        loading = true; error = null
        scope.launch {
            try {
                val page = fetchMoreComments(reel.url, id, after)
                val merged = mergeComments(comments, page.comments)
                cursor = cursorAfter(after, page.nextCursor, page.comments.size, merged.size - comments.size)
                comments = merged
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = messageFor(e)
            } finally {
                loading = false
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(horizontal = 24.dp).navigationBarsPadding()) {
            Text("Comments", style = MaterialTheme.typography.titleLarge)
            Text(
                commentsSummary(comments.size, reel.commentCount?.toLong()),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            LazyColumn(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                items(comments) { c -> CommentRow(c, now) }
                item {
                    when {
                        loading -> CircularProgressIndicator(Modifier.padding(8.dp))
                        cursor != null && mediaId != null -> TextButton(onClick = { loadMore() }) {
                            Text(if (error == null) "Load more comments" else "Retry")
                        }
                    }
                    error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                    Spacer(Modifier.height(16.dp))
                }
            }
        }
    }
}

/** Author and age above the text, the like count on the right. */
@Composable
private fun CommentRow(c: Comment, now: Long) {
    Row(Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(c.author ?: "unknown", style = MaterialTheme.typography.labelLarge)
                c.createdAt?.let {
                    Text(
                        formatAge(it.toLong(), now),
                        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            // Set off from the author line, so the names stand out when scanning the list.
            Text(
                c.text, style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.padding(start = 12.dp, top = 4.dp),
            )
        }
        Text(
            "♥ ${c.likeCount}",
            style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = 12.dp).semantics { contentDescription = "Likes: ${c.likeCount}" },
        )
    }
}

/** Speech-bubble glyph (material-icons-core has none). */
internal val CommentIcon: ImageVector = ImageVector.Builder(
    "Comment", 24.dp, 24.dp, 24f, 24f,
).apply {
    path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
        moveTo(21.99f, 4f); curveToRelative(0f, -1.1f, -0.89f, -2f, -1.99f, -2f); horizontalLineTo(4f)
        curveToRelative(-1.1f, 0f, -2f, 0.9f, -2f, 2f); verticalLineToRelative(12f)
        curveToRelative(0f, 1.1f, 0.9f, 2f, 2f, 2f); horizontalLineToRelative(14f); lineToRelative(4f, 4f)
        lineToRelative(-0.01f, -18f); close()
    }
}.build()
