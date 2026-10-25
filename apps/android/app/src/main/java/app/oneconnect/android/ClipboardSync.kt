package app.oneconnect.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context

/** Process-owned so activity recreation cannot replay clipboard history. Call on Main. */
object ClipboardSync {
    private val seen = linkedSetOf<String>()
    private val changes = ClipboardChanges()

    fun receive(context: Context, snapshot: Snapshot) {
        val incoming = snapshot.messages.filter { it.id !in seen }
        seen.addAll(snapshot.messages.map { it.id })
        while (seen.size > 400) seen.remove(seen.first())
        val latest = incoming.lastOrNull { message ->
            message.kind in listOf("clipboard", "clipboardSync") && snapshot.peers.any { peer ->
                peer.id == message.peerId && peer.paired && peer.permissions.receiveText &&
                    (message.kind != "clipboardSync" || peer.permissions.syncClipboard)
            }
        } ?: return
        runCatching {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("OneConnect", latest.text))
            changes.received(latest.text)
        }
    }

    fun changed(text: String, peers: List<Peer>): List<String> = changes.changed(text, peers)
}

internal class ClipboardChanges {
    private var previous: String? = null
    private var recipients = emptySet<String>()
    fun received(text: String) { previous = text }
    fun changed(text: String, peers: List<Peer>): List<String> {
        val enabled = peers.filter { it.paired && it.online && it.permissions.syncClipboard }.map { it.id }.toSet()
        val targets = if (previous != null && previous != text && text.isNotBlank() && text.toByteArray().size <= 32768) enabled.intersect(recipients) else emptySet()
        previous = text
        recipients = enabled
        return targets.toList()
    }
}
