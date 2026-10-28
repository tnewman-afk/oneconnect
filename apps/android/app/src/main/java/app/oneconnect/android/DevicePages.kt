package app.oneconnect.android

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable internal fun LibraryPage(peer: Peer, state: AppState, photos: Boolean,
    onCommand: (String, List<Pair<String, String>>) -> Unit, onPublish: (Boolean) -> Unit) {
    var local by rememberSaveable(peer.id) { mutableStateOf(false) }
    val page = state.snapshot.libraries.find { it.peerId == peer.id }
    val connected = state.running && peer.paired && peer.online
    fun browse(offset: Int = 0) = onCommand("browseLibrary", listOf("peerId" to peer.id, "offset" to offset.toString()))
    LaunchedEffect(peer.id, connected, local) { if (connected && !local) browse() }
    val items = (if (local) state.snapshot.sharedItems else page?.items.orEmpty()).filter { !photos || it.photo }
    Column(Modifier.fillMaxSize().padding(horizontal = 20.dp)) {
        PageHeading(if (photos) stringResource(R.string.tab_photos) else stringResource(R.string.phone_files), if (local) stringResource(R.string.phone_local_help) else stringResource(R.string.library_shared_by, peer.name))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(selected = !local, onClick = { local = false }, label = { Text(peer.name, maxLines = 1) }, modifier = Modifier.weight(1f))
            FilterChip(selected = local, onClick = { local = true }, label = { Text(stringResource(R.string.local_this_phone)) })
        }
        if (local) {
            Text(stringResource(R.string.phone_library_help), style = MaterialTheme.typography.bodySmall)
            Button(onClick = { onPublish(photos) }, enabled = state.running && !state.busy) { Text(if (photos) stringResource(R.string.phone_add_photos) else stringResource(R.string.library_add)) }
        } else {
            Text(stringResource(R.string.phone_remote_help), style = MaterialTheme.typography.bodySmall)
            Row {
                TextButton(onClick = { browse() }, enabled = connected && !state.busy) { Text(stringResource(R.string.action_refresh)) }
                page?.nextOffset?.let { offset -> TextButton(onClick = { browse(offset) }, enabled = connected && !state.busy) { Text(stringResource(R.string.phone_next_page)) } }
            }
            if (!connected) Text(stringResource(R.string.phone_connect_to_browse))
            if (page?.loading == true) LinearProgressIndicator(Modifier.fillMaxWidth())
            page?.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
        if (items.isEmpty() && page?.loading != true) Text(if (photos) stringResource(R.string.phone_no_photos) else stringResource(R.string.phone_no_files), modifier = Modifier.padding(vertical = 16.dp))
        LazyVerticalGrid(columns = GridCells.Fixed(if (photos) 2 else 1), contentPadding = PaddingValues(vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(items, key = { it.id }) { item ->
                val downloaded = state.snapshot.transfers.lastOrNull { it.peerId == peer.id && it.direction == "receive" && it.status == "complete" && it.fileName == item.name }
                val context = LocalContext.current
                val imagePath = if (local) java.io.File(context.filesDir, "engine.shared/${item.id}-${item.name}")
                    else downloaded?.let { java.io.File(state.snapshot.receiveDirectory, it.fileName) }
                val thumbnail by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, imagePath?.absolutePath) {
                    value = if (item.photo && imagePath != null) withContext(Dispatchers.IO) {
                        runCatching {
                            android.graphics.ImageDecoder.decodeBitmap(android.graphics.ImageDecoder.createSource(imagePath)) { decoder, info, _ ->
                                decoder.setTargetSampleSize((maxOf(info.size.width, info.size.height) / 480).coerceAtLeast(1))
                            }.asImageBitmap()
                        }.getOrNull()
                    } else null
                }
                Surface(shape = RoundedCornerShape(18.dp), color = MaterialTheme.colorScheme.surface) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (photos) {
                            if (thumbnail != null) Image(thumbnail!!, item.name, Modifier.fillMaxWidth().height(120.dp), contentScale = ContentScale.Crop)
                            else Box(Modifier.fillMaxWidth().height(100.dp), contentAlignment = Alignment.Center) { Icon(Icons.Outlined.Image, null, Modifier.size(36.dp)) }
                        }
                        Text(item.name, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                        Text(formatBytes(item.size), style = MaterialTheme.typography.bodySmall)
                        if (local) TextButton(onClick = { onCommand("removeSharedFile", listOf("itemId" to item.id)) }, enabled = !state.busy) { Text(stringResource(R.string.phone_remove)) }
                        else TextButton(onClick = { onCommand("downloadSharedFile", listOf("peerId" to peer.id, "itemId" to item.id)) }, enabled = connected && !state.busy && peer.permissions.receiveFiles) { Text(stringResource(R.string.library_download)) }
                    }
                }
            }
        }
    }
}

@Composable internal fun MediaPage(peer: Peer, state: AppState, onCommand: (String, List<Pair<String, String>>) -> Unit) {
    val media = state.snapshot.media.find { it.peerId == peer.id && System.currentTimeMillis() / 1000 - it.updatedAt in 0..10 }
    val status = media?.status
    val enabled = state.running && peer.paired && peer.online && !state.busy
    fun command(action: String, position: Long = 0) {
        if (status != null) onCommand("mediaCommand", listOf("peerId" to peer.id, "sessionId" to status.sessionId, "command" to action, "positionMs" to position.toString()))
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(18.dp)) {
        PageHeading(stringResource(R.string.tab_media), stringResource(R.string.media_subtitle, peer.name))
        if (status == null || !peer.online) {
            EmptyCard(Icons.Outlined.PlayCircle, stringResource(R.string.media_no_player), stringResource(R.string.media_no_player_help))
        } else {
            Icon(Icons.Outlined.MusicNote, null, Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
            Text(status.title.ifBlank { stringResource(R.string.media_on_device, peer.name) }, style = MaterialTheme.typography.headlineSmall)
            Text(status.artist, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(stringResource(if (status.playing) R.string.media_playing else R.string.media_paused))
            var position by remember(status.sessionId) { mutableFloatStateOf(status.positionMs.toFloat()) }
            var dragging by remember(status.sessionId) { mutableStateOf(false) }
            LaunchedEffect(status.positionMs, dragging) { if (!dragging) position = status.positionMs.toFloat() }
            if (status.durationMs > 0) {
                Slider(value = position.coerceIn(0f, status.durationMs.toFloat()), onValueChange = { dragging = true; position = it },
                    onValueChangeFinished = { command("seek", position.toLong()); dragging = false }, valueRange = 0f..status.durationMs.toFloat(), enabled = enabled && "seek" in status.actions)
                Text(stringResource(R.string.media_position, mediaTime(position.toLong()), mediaTime(status.durationMs)))
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                IconButton(onClick = { command("previous") }, enabled = enabled && "previous" in status.actions) { Icon(Icons.Outlined.SkipPrevious, stringResource(R.string.media_previous)) }
                IconButton(onClick = { command("seek", (status.positionMs - 15000).coerceAtLeast(0)) }, enabled = enabled && "seek" in status.actions) { Icon(Icons.Outlined.FastRewind, stringResource(R.string.media_back15)) }
                val action = if (status.playing) "pause" else "play"
                FilledIconButton(onClick = { command(action) }, enabled = enabled && action in status.actions) { Icon(if (status.playing) Icons.Outlined.Pause else Icons.Outlined.PlayArrow, stringResource(if (status.playing) R.string.media_pause else R.string.media_play)) }
                IconButton(onClick = { command("seek", (status.positionMs + 15000).coerceAtMost(status.durationMs)) }, enabled = enabled && "seek" in status.actions) { Icon(Icons.Outlined.FastForward, stringResource(R.string.media_forward15)) }
                IconButton(onClick = { command("next") }, enabled = enabled && "next" in status.actions) { Icon(Icons.Outlined.SkipNext, stringResource(R.string.media_next)) }
            }
            media.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
        // The volume shows even with nothing playing.
        if (peer.online) VolumeControl(peer, state, enabled)
        Text(stringResource(R.string.media_notification_hint), style = MaterialTheme.typography.bodySmall)
    }
}
private fun mediaTime(ms: Long) = "${ms / 60000}:${(ms / 1000 % 60).toString().padStart(2, '0')}"
