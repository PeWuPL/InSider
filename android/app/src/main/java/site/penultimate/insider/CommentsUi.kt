package site.penultimate.insider

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp
import uniffi.insider_core.Comment
import uniffi.insider_core.ReelInfo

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
    total == null || total <= shown -> "$shown comments".replace("1 comments", "1 comment")
    else -> "Showing $shown of $total comments"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun CommentsSheet(reel: ReelInfo, onDismiss: () -> Unit) {
    val now = remember { System.currentTimeMillis() / 1000 }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(horizontal = 24.dp).navigationBarsPadding()) {
            Text("Comments", style = MaterialTheme.typography.titleLarge)
            Text(
                commentsSummary(reel.comments.size, reel.commentCount?.toLong()),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            LazyColumn(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                items(reel.comments) { c -> CommentRow(c, now) }
                item { Spacer(Modifier.height(16.dp)) }
            }
        }
    }
}

@Composable
private fun CommentRow(c: Comment, now: Long) {
    Column {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(c.author ?: "unknown", style = MaterialTheme.typography.labelLarge)
            c.createdAt?.let {
                Text(
                    formatAge(it.toLong(), now),
                    style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (c.likeCount > 0UL) {
                Text(
                    "♥ ${c.likeCount}",
                    style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Text(c.text, style = MaterialTheme.typography.bodyMedium)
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
