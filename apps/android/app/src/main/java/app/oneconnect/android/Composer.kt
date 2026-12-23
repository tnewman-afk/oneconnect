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
    Surface(modifier.fillMaxWidth(), shape = RoundedCornerShape(Tokens.Radius.sheet), color = MaterialTheme.colorScheme.surfaceContainerHigh, border = androidx.compose.foundation.BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant)) {
        Row(Modifier.padding(horizontal = 6.dp, vertical = 4.dp), verticalAlignment = Alignment.Bottom) {
            IconButton(onClick = { Haptics.play(Haptics.Kind.TAP); onFiles() }, enabled = enabled && !filesBusy, modifier = Modifier.padding(bottom = 4.dp)) { Icon(Icons.Outlined.AttachFile, stringResource(R.string.composer_attach)) }
            TextField(
                value = text, onValueChange = { text = it }, enabled = enabled, maxLines = 5,
                placeholder = { Text(if (enabled) stringResource(R.string.phone_composer_placeholder) else stringResource(R.string.composer_placeholder_offline, peer.name), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                colors = androidx.compose.ui.graphics.Color.Transparent.let { clear -> TextFieldDefaults.colors(focusedContainerColor = clear, unfocusedContainerColor = clear, disabledContainerColor = clear, focusedIndicatorColor = clear, unfocusedIndicatorColor = clear, disabledIndicatorColor = clear) },
                modifier = Modifier.weight(1f).semantics { contentDescription = label },
            )
            // Paste makes way for the message once there is one.
            if (text.isEmpty()) IconButton(onClick = {
                val pasted = onPaste()
                if (pasted.isNotBlank()) text = pasted
            }, enabled = enabled, modifier = Modifier.padding(bottom = 4.dp)) { Icon(Icons.Outlined.ContentPaste, stringResource(R.string.action_paste)) }
            if (link && onOpen != null) IconButton(onClick = { onOpen(text.trim()); text = "" }, enabled = enabled, modifier = Modifier.padding(bottom = 4.dp)) {
                Icon(Icons.AutoMirrored.Outlined.OpenInNew, stringResource(R.string.action_open_on, peer.name))
            }
            FilledIconButton(onClick = { onSend(text.trim(), if (link) "link" else "text"); text = "" }, enabled = enabled && shareableText(text), modifier = Modifier.padding(start = 2.dp, end = 2.dp, bottom = 4.dp).size(48.dp)) {
                Icon(if (link) Icons.Outlined.Link else Icons.AutoMirrored.Outlined.Send, stringResource(if (link) R.string.action_send_link else R.string.action_send))
            }
        }
    }
}
