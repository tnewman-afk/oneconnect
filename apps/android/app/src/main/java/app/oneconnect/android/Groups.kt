package app.oneconnect.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

/** Group changes and sends, handled by the engine; see crates/core/src/groups.rs. */
typealias GroupAction = (action: String, fields: Map<String, JsonElement>) -> Unit

/** A selection id for a group, kept apart from device ids. */
fun groupSelection(id: String) = "group:$id"

/** Groups under the devices: one card each, and New group. */
internal fun LazyListScope.groupsSection(state: AppState, selectedId: String?, onSelect: (String) -> Unit, onNew: () -> Unit) {
    item {
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.nav_groups), style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f).semantics { heading() })
            TextButton(onClick = onNew, enabled = state.running && state.snapshot.peers.any { it.paired }) {
                Icon(Icons.Outlined.Add, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.group_new))
            }
        }
    }
    items(state.snapshot.groups, key = { "group-${it.id}" }) { group ->
        val selected = selectedId == groupSelection(group.id)
        Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = if (selected) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surface,
            modifier = Modifier.fillMaxWidth().clickable(role = Role.Button) { onSelect(groupSelection(group.id)) }.testTag("group-${group.id}")) {
            Row(Modifier.padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.Groups, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Column(Modifier.padding(start = 12.dp).weight(1f)) {
                    Text(group.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(pluralStringResource(R.plurals.group_member_count, group.members.size, group.members.size), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** Asks for a group's name: to make a group, or to rename one. */
@Composable internal fun GroupNameDialog(initial: String, confirm: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var name by rememberSaveable { mutableStateOf(initial) }
    val valid = name.trim().codePointCount(0, name.trim().length) in 1..64
    AlertDialog(onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.group_name_field)) },
        text = { OutlinedTextField(name, { name = it }, singleLine = true, label = { Text(stringResource(R.string.group_name_field)) }, isError = name.isNotEmpty() && !valid) },
        confirmButton = { Button(onClick = { onConfirm(name.trim()) }, enabled = valid) { Text(confirm) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } })
}

/**
 * One of this phone's groups: which paired devices belong, and a composer
 * that sends text and links to all of them. Groups stay on this phone.
 */
@Composable internal fun GroupScreen(group: DeviceGroup, state: AppState, onBack: (() -> Unit)?, onGroup: GroupAction, paste: () -> String) {
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val paired = state.snapshot.peers.filter { it.paired }
    val members = group.members.toSet()
    fun setMembers(next: List<String>) = onGroup("setGroupMembers", mapOf("groupId" to JsonPrimitive(group.id), "members" to JsonArray(next.map(::JsonPrimitive))))
    Column(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (onBack != null) IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, stringResource(R.string.action_back)) }
                    Icon(Icons.Outlined.Groups, null, Modifier.padding(end = 10.dp))
                    Column(Modifier.weight(1f)) {
                        Text(group.name, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
                        Text(pluralStringResource(R.plurals.group_member_count, group.members.size, group.members.size), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    IconButton(onClick = { renaming = true }, enabled = state.running) { Icon(Icons.Outlined.Edit, stringResource(R.string.group_rename, group.name)) }
                    IconButton(onClick = { deleting = true }, enabled = state.running) { Icon(Icons.Outlined.Delete, stringResource(R.string.group_delete)) }
                }
            }
            item { Text(stringResource(R.string.group_members, group.name), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 8.dp).semantics { heading() }) }
            items(paired, key = { it.id }) { peer ->
                val checked = peer.id in members
                Row(Modifier.fillMaxWidth().toggleable(value = checked, enabled = state.running, role = Role.Checkbox) { on ->
                    setMembers(if (on) group.members + peer.id else group.members - peer.id)
                }.padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = checked, onCheckedChange = null, enabled = state.running)
                    Text(peer.name, Modifier.padding(start = 8.dp))
                }
            }
            if (group.members.isEmpty()) item { Text(stringResource(R.string.group_no_members), color = MaterialTheme.colorScheme.onSurfaceVariant) }
            item { Text(stringResource(R.string.group_offline_later_phone), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 8.dp)) }
        }
        // The composer names the group; files go device by device from each device's screen.
        val target = Peer(id = groupSelection(group.id), name = group.name, platform = "", deviceType = "", address = "")
        Composer(target, enabled = state.running && group.members.isNotEmpty(), filesBusy = true,
            onSend = { text, kind -> onGroup("sendTextToGroup", mapOf("groupId" to JsonPrimitive(group.id), "text" to JsonPrimitive(text), "kind" to JsonPrimitive(kind))) },
            onFiles = {}, onPaste = paste, modifier = Modifier.padding(12.dp))
    }
    if (renaming) GroupNameDialog(group.name, stringResource(R.string.action_save), { renaming = false }) { name ->
        renaming = false
        onGroup("renameGroup", mapOf("groupId" to JsonPrimitive(group.id), "name" to JsonPrimitive(name)))
    }
    if (deleting) AlertDialog(onDismissRequest = { deleting = false },
        title = { Text(stringResource(R.string.group_delete_confirm, group.name)) },
        confirmButton = { Button(onClick = { deleting = false; onGroup("deleteGroup", mapOf("groupId" to JsonPrimitive(group.id))) }) { Text(stringResource(R.string.group_delete)) } },
        dismissButton = { TextButton(onClick = { deleting = false }) { Text(stringResource(R.string.action_cancel)) } })
}
