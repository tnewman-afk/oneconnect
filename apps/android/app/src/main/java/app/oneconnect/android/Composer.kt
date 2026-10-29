package app.oneconnect.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * One composer per device. A message that is only a web address goes as a
 * link; Paste reads the clipboard only when tapped.
 */
@Composable internal fun Composer(
    peer: Peer, enabled: Boolean, filesBusy: Boolean,
    onSend: (text: String, kind: String) -> Unit, onFiles: () -> Unit, onPaste: () -> String,
    modifier: Modifier = Modifier,
    /** When the device opens links this phone sends (Open on device). */
    onOpen: ((String) -> Unit)? = null,
) {
    var text by rememberSaveable(peer.id) { mutableStateOf("") }
    val link = isLink(text)
    val label = stringResource(R.string.composer_label, peer.name)
    Surface(modifier.fillMaxWidth(), shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface, tonalElevation = 3.dp, shadowElevation = 3.dp) {
        Row(Modifier.padding(horizontal = 4.dp, vertical = 6.dp), verticalAlignment = Alignment.Bottom) {
            IconButton(onClick = { Haptics.play(Haptics.Kind.TAP); onFiles() }, enabled = enabled && !filesBusy) { Icon(Icons.Outlined.AttachFile, stringResource(R.string.composer_attach)) }
            IconButton(onClick = {
                val pasted = onPaste()
                if (pasted.isNotBlank()) text = if (text.isBlank()) pasted else "${text.trimEnd()}\n$pasted"
            }, enabled = enabled) { Icon(Icons.Outlined.ContentPaste, stringResource(R.string.action_paste)) }
            TextField(
                value = text, onValueChange = { text = it }, enabled = enabled, maxLines = 5,
                placeholder = { Text(if (enabled) stringResource(R.string.phone_composer_placeholder) else stringResource(R.string.composer_placeholder_offline, peer.name)) },
                colors = TextFieldDefaults.colors(focusedContainerColor = MaterialTheme.colorScheme.surface, unfocusedContainerColor = MaterialTheme.colorScheme.surface, disabledContainerColor = MaterialTheme.colorScheme.surface),
                modifier = Modifier.weight(1f).semantics { contentDescription = label },
            )
            if (link && onOpen != null) IconButton(onClick = { onOpen(text.trim()); text = "" }, enabled = enabled) {
                Icon(Icons.AutoMirrored.Outlined.OpenInNew, stringResource(R.string.action_open_on, peer.name))
            }
            FilledIconButton(onClick = { onSend(text.trim(), if (link) "link" else "text"); text = "" }, enabled = enabled && shareableText(text), modifier = Modifier.padding(start = 4.dp, end = 4.dp)) {
                Icon(if (link) Icons.Outlined.Link else Icons.AutoMirrored.Outlined.Send, stringResource(if (link) R.string.action_send_link else R.string.action_send))
            }
        }
    }
}
