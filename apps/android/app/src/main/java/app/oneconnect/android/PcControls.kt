package app.oneconnect.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.VolumeOff
import androidx.compose.material.icons.automirrored.outlined.VolumeUp
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.*
import java.util.UUID

/** A PC's quick action, from what it shares over the "commands" channel. */
data class PcCommand(val id: String, val name: String?, val confirm: Boolean)

fun Snapshot.pcCommands(peerId: String): List<PcCommand> =
    ((channel(peerId, "commands", "list") as? JsonObject)?.get("items") as? JsonArray).orEmpty().mapNotNull { item ->
        val o = item as? JsonObject ?: return@mapNotNull null
        val id = (o["id"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null
        PcCommand(id, (o["name"] as? JsonPrimitive)?.contentOrNull, (o["confirm"] as? JsonPrimitive)?.booleanOrNull ?: true)
    }

private val PRESET_LABELS = mapOf("lock" to R.string.command_lock, "sleep" to R.string.command_sleep, "shutdown" to R.string.command_shutdown, "mute" to R.string.command_mute)
private val PRESET_ICONS = mapOf("lock" to Icons.Outlined.Lock, "sleep" to Icons.Outlined.Bedtime, "shutdown" to Icons.Outlined.PowerSettingsNew, "mute" to Icons.AutoMirrored.Outlined.VolumeOff)

/** The words for a quick action: ours for presets, the PC's name for its own. */
fun commandLabel(snapshot: Snapshot, peerId: String, id: String): UiText =
    PRESET_LABELS[id]?.let { uiText(it) } ?: UiText.Raw(snapshot.pcCommands(peerId).find { it.id == id }?.name ?: id)

fun commandIcon(id: String): ImageVector = PRESET_ICONS[id] ?: Icons.Outlined.Bolt

/** Send one channel request without waiting; failures surface as the device's own replies. */
internal fun channelSend(peer: Peer, channel: String, key: String, body: JsonElement) {
    // A download or a PC action is a confirm; touchpad clicks and keys are taps.
    Haptics.play(if ((channel == "folders" && key == "get") || (channel == "commands" && key == "run") || channel == "photos") Haptics.Kind.CONFIRM else Haptics.Kind.TAP)
    ConnectionRepository.launch { ConnectionRepository.channelSend(peer.id, channel, key, body) }
}

/** "Sleep on Studio PC?" before anything that would interrupt the PC. */
@Composable internal fun ConfirmCommand(peer: Peer, state: AppState, command: PcCommand?, onDone: () -> Unit) {
    command ?: return
    val name = commandLabel(state.snapshot, peer.id, command.id).text()
    AlertDialog(onDismissRequest = onDone,
        title = { Text(stringResource(R.string.command_confirm, name, peer.name)) },
        confirmButton = { TextButton(onClick = { channelSend(peer, "commands", "run", buildJsonObject { put("id", command.id) }); onDone() }) { Text(stringResource(R.string.command_run)) } },
        dismissButton = { TextButton(onClick = onDone) { Text(stringResource(R.string.action_cancel)) } })
}

/** The PC's volume and mute, when it lets this phone control its media. */
@Composable internal fun VolumeControl(peer: Peer, state: AppState, enabled: Boolean) {
    val body = state.snapshot.channel(peer.id, "volume", "output") as? JsonObject ?: return
    val level = (body["level"] as? JsonPrimitive)?.intOrNull ?: return
    val muted = (body["muted"] as? JsonPrimitive)?.booleanOrNull ?: false
    var dragging by remember { mutableStateOf<Float?>(null) }
    val shown = dragging ?: level.toFloat()
    val description = stringResource(R.string.volume_level, shown.toInt())
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        IconButton(onClick = { channelSend(peer, "volume", "set", buildJsonObject { put("muted", !muted) }) }, enabled = enabled) {
            Icon(if (muted) Icons.AutoMirrored.Outlined.VolumeOff else Icons.AutoMirrored.Outlined.VolumeUp, stringResource(if (muted) R.string.volume_unmute else R.string.volume_mute))
        }
        Slider(value = shown, onValueChange = { dragging = it }, valueRange = 0f..100f, enabled = enabled,
            onValueChangeFinished = { dragging?.let { v -> channelSend(peer, "volume", "set", buildJsonObject { put("level", v.toInt()) }) }; dragging = null },
            modifier = Modifier.weight(1f).semantics { contentDescription = description })
    }
}

private data class Listing(val entries: List<Triple<String, Boolean, Long>>, val error: String?)

/** Browse the folders a PC shares and download files from them. */
@Composable internal fun FoldersPage(peer: Peer, state: AppState) {
    val roots = ((state.snapshot.channel(peer.id, "folders", "roots") as? JsonObject)?.get("items") as? JsonArray).orEmpty()
        .mapNotNull { (it as? JsonObject)?.let { o -> ((o["id"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null) to ((o["name"] as? JsonPrimitive)?.contentOrNull ?: "") } }
    var root by rememberSaveable(peer.id) { mutableStateOf<String?>(null) }
    var path by rememberSaveable(peer.id) { mutableStateOf("") }
    var listing by remember { mutableStateOf<Listing?>(null) }
    val enabled = state.running && peer.online
    LaunchedEffect(root, path, enabled) {
        val current = root ?: return@LaunchedEffect
        listing = null
        if (!enabled) return@LaunchedEffect
        val request = UUID.randomUUID().toString()
        // Listen first, so a quick answer isn't missed.
        val reply = launch {
            val message = withTimeoutOrNull(10_000) {
                ConnectionRepository.channelMessages.filter { m ->
                    m.peerId == peer.id && m.channel == "folders" && m.key == "listing" && ((m.body as? JsonObject)?.get("request") as? JsonPrimitive)?.contentOrNull == request
                }.first()
            }
            val body = message?.body as? JsonObject
            listing = Listing(
                (body?.get("entries") as? JsonArray).orEmpty().mapNotNull { e ->
                    val o = e as? JsonObject ?: return@mapNotNull null
                    Triple((o["name"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null, (o["dir"] as? JsonPrimitive)?.booleanOrNull ?: false, (o["size"] as? JsonPrimitive)?.longOrNull ?: 0)
                },
                (body?.get("error") as? JsonPrimitive)?.contentOrNull ?: if (message == null) peer.name else null,
            )
        }
        ConnectionRepository.channelSend(peer.id, "folders", "list", buildJsonObject { put("request", request); put("root", current); put("path", path) })
        reply.join()
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 20.dp)) {
        PageHeading(stringResource(R.string.folders_title), if (root == null) stringResource(R.string.library_shared_by, peer.name) else roots.find { it.first == root }?.second.orEmpty() + if (path.isEmpty()) "" else "/$path")
        if (root != null) TextButton(onClick = { if (path.isEmpty()) root = null else path = path.substringBeforeLast('/', "") }) {
            Icon(Icons.Outlined.ArrowUpward, null); Spacer(Modifier.width(8.dp)); Text(stringResource(R.string.folders_up))
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
            if (root == null) {
                if (roots.isEmpty()) item { Text(stringResource(R.string.folders_none, peer.name), Modifier.padding(vertical = 16.dp)) }
                items(roots, key = { it.first }) { (id, name) -> FolderRow(Icons.Outlined.Folder, name, null, enabled) { root = id; path = "" } }
            } else {
                val current = listing
                when {
                    current == null -> item { Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) { CircularProgressIndicator(Modifier.size(20.dp)); Spacer(Modifier.width(12.dp)); Text(stringResource(R.string.folders_loading)) } }
                    current.error != null -> item { Text(current.error, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(vertical = 16.dp)) }
                    current.entries.isEmpty() -> item { Text(stringResource(R.string.folders_empty), Modifier.padding(vertical = 16.dp)) }
                    else -> items(current.entries, key = { it.first }) { (name, dir, size) ->
                        val full = if (path.isEmpty()) name else "$path/$name"
                        if (dir) FolderRow(Icons.Outlined.Folder, name, null, enabled) { path = full }
                        else {
                            val label = stringResource(R.string.folders_download, name)
                            FolderRow(Icons.Outlined.Description, name, formatBytes(size), enabled, label) {
                                channelSend(peer, "folders", "get", buildJsonObject { put("root", root!!); put("path", full) })
                                ConnectionRepository.notice(uiText(R.string.folders_sending, name))
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable private fun FolderRow(icon: ImageVector, name: String, detail: String?, enabled: Boolean, action: String? = null, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(enabled = enabled, onClick = onClick).semantics { if (action != null) stateDescription = action }.padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyLarge)
            detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        if (action != null) Icon(Icons.Outlined.Download, action)
    }
}
