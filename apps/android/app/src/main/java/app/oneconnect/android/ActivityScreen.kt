package app.oneconnect.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Chat
import androidx.compose.material.icons.automirrored.outlined.InsertDriveFile
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.text.DateFormat
import java.util.Calendar

/** What each Activity item can do; the activity owns intents and the clipboard. */
interface ActivityActions {
    fun cancel(transfer: Transfer)
    fun open(transfer: Transfer)
    fun share(transfer: Transfer)
    fun copy(message: ReceivedMessage)
    fun openLink(message: ReceivedMessage)
}

private fun dayKey(at: Long): Long = Calendar.getInstance().apply { timeInMillis = at; set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0) }.timeInMillis
private fun known(at: Long) = at in 1 until 8_640_000_000_000_000

@Composable private fun dayLabel(at: Long): String {
    if (!known(at)) return stringResource(R.string.time_earlier)
    val days = (dayKey(System.currentTimeMillis()) - dayKey(at)) / 86_400_000
    return when (days) {
        0L -> stringResource(R.string.time_today)
        1L -> stringResource(R.string.time_yesterday)
        else -> DateFormat.getDateInstance(DateFormat.MEDIUM).format(at)
    }
}

/** Newest first, grouped by day: the same timeline the desktop shows. */
internal fun LazyListScope.activityItems(entries: List<ActivityEntry>, peers: List<Peer>, showPeer: Boolean, actions: ActivityActions, savedToDownloads: (Transfer) -> Boolean) {
    val newest = entries.asReversed()
    var previous: Long? = null
    newest.forEach { entry ->
        val day = if (known(entry.at)) dayKey(entry.at) else -1L
        if (day != previous) {
            previous = day
            item(key = "day-$day") { Text(dayLabel(entry.at), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.fillMaxWidth().padding(top = 8.dp).semantics { heading() }, textAlign = androidx.compose.ui.text.style.TextAlign.Center) }
        }
        item(key = "${entry::class.simpleName}-${entry.id}") {
            val name = peers.find { it.id == entry.peerId }?.name ?: stringResource(R.string.device_fallback_name)
            when (entry) {
                is FileActivity -> FileItem(entry.transfer, name, showPeer, actions, savedToDownloads(entry.transfer))
                is MessageActivity -> MessageItem(entry.message, name, showPeer, actions)
            }
        }
    }
}

/** Like a conversation: what you sent sits on the right, what arrived on the left. */
@Composable private fun ItemCard(incoming: Boolean, content: @Composable ColumnScope.() -> Unit) {
    val colors = MaterialTheme.colorScheme
    val corner = Tokens.Radius.card
    Box(Modifier.fillMaxWidth(), contentAlignment = if (incoming) Alignment.CenterStart else Alignment.CenterEnd) {
        Surface(shape = RoundedCornerShape(corner, corner, if (incoming) corner else 4.dp, if (incoming) 4.dp else corner), color = if (incoming) colors.surface else colors.surfaceVariant, contentColor = colors.onSurface, border = if (incoming) hairline() else null,
            modifier = Modifier.fillMaxWidth(.9f)) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
        }
    }
}

/** An icon for what the file is, from its name. */
internal fun fileIcon(transfer: Transfer): ImageVector = when {
    transfer.isFolder -> Icons.Outlined.Folder
    else -> when (transfer.fileName.substringAfterLast('.', "").lowercase()) {
        "jpg", "jpeg", "png", "gif", "webp", "heic", "svg", "bmp" -> Icons.Outlined.Image
        "mp4", "mkv", "mov", "webm", "avi" -> Icons.Outlined.Movie
        "mp3", "flac", "wav", "ogg", "m4a", "opus" -> Icons.Outlined.MusicNote
        "pdf" -> Icons.Outlined.PictureAsPdf
        "zip", "7z", "rar", "gz", "tar", "xz" -> Icons.Outlined.FolderZip
        "apk" -> Icons.Outlined.Android
        "doc", "docx", "txt", "md", "odt", "rtf", "xls", "xlsx", "csv", "ppt", "pptx" -> Icons.Outlined.Description
        else -> Icons.AutoMirrored.Outlined.InsertDriveFile
    }
}

/** How far along a file is; it moves smoothly between the engine's reports. */
@Composable internal fun TransferBar(transfer: Transfer) {
    val share = if (transfer.totalBytes == 0L) 0f else (transfer.transferredBytes.toFloat() / transfer.totalBytes).coerceIn(0f, 1f)
    val shown by androidx.compose.animation.core.animateFloatAsState(share, if (LocalMotion.current) androidx.compose.animation.core.tween(400, easing = androidx.compose.animation.core.LinearEasing) else androidx.compose.animation.core.snap(), label = "transfer")
    LinearProgressIndicator(progress = { shown }, modifier = Modifier.fillMaxWidth().height(4.dp), trackColor = MaterialTheme.colorScheme.outlineVariant, drawStopIndicator = {})
}

@Composable private fun transferState(transfer: Transfer, peerName: String, saved: Boolean): String = when {
    transfer.status in setOf("complete", "completed") && transfer.direction == "receive" -> stringResource(if (saved) R.string.phone_saved_to_downloads else R.string.phone_kept_private)
    transfer.status in setOf("complete", "completed") -> stringResource(R.string.transfer_delivered)
    transfer.status == "hashing" -> stringResource(R.string.transfer_preparing)
    transfer.status == "queued" -> stringResource(R.string.transfer_waiting_for, peerName)
    transfer.status == "waiting" -> stringResource(R.string.transfer_waiting_accept, peerName)
    transfer.status in setOf("sending", "receiving") -> stringResource(R.string.transfer_percent, if (transfer.totalBytes == 0L) 0 else (transfer.transferredBytes * 100 / transfer.totalBytes).toInt())
    transfer.status == "failed" -> transfer.error ?: stringResource(if (transfer.direction == "receive") R.string.transfer_failed_receive else R.string.transfer_failed_send)
    transfer.status == "cancelled" -> stringResource(R.string.transfer_cancelled)
    else -> transfer.status
}

@Composable private fun FileItem(transfer: Transfer, peerName: String, showPeer: Boolean, actions: ActivityActions, saved: Boolean) {
    val incoming = transfer.direction == "receive"
    ItemCard(incoming) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(fileIcon(transfer), null, Modifier.size(24.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Column(Modifier.padding(start = 14.dp).weight(1f)) {
                Text(transfer.fileName, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                val meta = listOfNotNull(
                    if (showPeer) stringResource(if (incoming) R.string.activity_from_device else R.string.activity_to_device, peerName) else null,
                    formatBytes(transfer.totalBytes), transferState(transfer, peerName, saved),
                ).joinToString(" · ")
                Text(meta, style = MaterialTheme.typography.bodyMedium, color = if (transfer.status == "failed") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 2.dp))
            }
        }
        if (!transfer.isFinished()) {
            TransferBar(transfer)
            TextButton(onClick = { actions.cancel(transfer) }, contentPadding = PaddingValues(horizontal = 8.dp)) { Text(stringResource(R.string.transfer_cancel_named, transfer.fileName), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        } else if (incoming && transfer.status == "complete" && !transfer.isFolder) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilledTonalButton(shape = ControlShape, onClick = { actions.open(transfer) }) { Icon(Icons.AutoMirrored.Outlined.OpenInNew, null, Modifier.size(16.dp)); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.action_open)) }
            TextButton(onClick = { actions.share(transfer) }) { Icon(Icons.Outlined.Share, null, Modifier.size(16.dp)); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.action_share)) }
        }
    }
}

@Composable private fun MessageItem(message: ReceivedMessage, peerName: String, showPeer: Boolean, actions: ActivityActions) {
    val link = message.kind == "link" || isLink(message.text)
    val sent = message.direction == "send"
    ItemCard(incoming = !sent) {
        val kind = stringResource(when { message.kind.startsWith("clipboard") -> R.string.activity_kind_clipboard; link -> R.string.activity_kind_link; else -> R.string.activity_kind_text })
        val meta = listOfNotNull(
            if (showPeer) stringResource(if (sent) R.string.activity_to_device else R.string.activity_from_device, peerName) else null, kind,
            if (!sent) null else when (message.delivery) {
                "opened" -> stringResource(R.string.delivery_opened)
                "delivered" -> stringResource(R.string.delivery_delivered)
                "queued" -> stringResource(R.string.delivery_queued, peerName)
                "expired" -> stringResource(R.string.delivery_expired, peerName)
                else -> stringResource(R.string.delivery_sent)
            },
        ).joinToString(" · ")
        Text(message.text, maxLines = 12, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge, textDecoration = if (link) androidx.compose.ui.text.style.TextDecoration.Underline else null)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(meta, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
            if (link) FilledTonalButton(shape = ControlShape, onClick = { actions.openLink(message) }) { Text(stringResource(R.string.action_open)) }
            TextButton(onClick = { actions.copy(message) }) { Icon(Icons.Outlined.ContentCopy, null, Modifier.size(16.dp)); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.action_copy)) }
        }
    }
}

/** Activity for every device, with a device filter. */
@Composable internal fun ActivityScreen(snapshot: Snapshot, actions: ActivityActions, savedToDownloads: (Transfer) -> Boolean) {
    var filter by rememberSaveable { mutableStateOf<String?>(null) }
    val paired = snapshot.peers.filter { it.paired }
    val entries = snapshot.activity(filter)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 20.dp, vertical = 22.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item { Text(stringResource(R.string.nav_activity), style = MaterialTheme.typography.headlineLarge, modifier = Modifier.semantics { heading() }) }
        if (paired.size > 1) item {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                item { FilterChip(selected = filter == null, onClick = { filter = null }, label = { Text(stringResource(R.string.phone_all_activity)) }) }
                items(paired, key = { it.id }) { peer -> FilterChip(selected = filter == peer.id, onClick = { filter = peer.id }, label = { Text(peer.name) }) }
            }
        }
        if (entries.isEmpty()) item { EmptyCard(Icons.AutoMirrored.Outlined.Chat, stringResource(R.string.activity_empty_title), stringResource(R.string.activity_empty_all)) }
        activityItems(entries, snapshot.peers, showPeer = filter == null, actions, savedToDownloads)
    }
}
