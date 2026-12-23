package app.oneconnect.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.core.content.FileProvider
import java.io.File

/** Process-owned so activity recreation cannot replay clipboard history. Call on Main. */
object ClipboardSync {
    private val seen = linkedSetOf<String>()
    private val changes = ClipboardChanges()
    /** Images a device allowed to use this clipboard said it is sending: (device, file name, when). */
    private val expected = mutableListOf<Triple<String, String, Long>>()

    fun expectImage(peer: String, name: String) {
        val now = System.currentTimeMillis()
        expected.removeAll { now - it.third > IMAGE_WAIT_MS }
        if (expected.size < 8 && name.isNotBlank() && name.none { it == '/' || it == '\\' }) expected += Triple(peer, name, now)
    }

    fun receive(context: Context, snapshot: Snapshot) {
        receiveImage(context, snapshot)
        val incoming = snapshot.received.filter { it.id !in seen }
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

    /**
     * An announced image that arrived goes on the clipboard, once. Saving a
     * received file to Downloads removes the app's own copy, so the clipboard
     * points at the saved one; the service saves first, then calls this.
     */
    private fun receiveImage(context: Context, snapshot: Snapshot) {
        val (arrived, transfer) = expected.firstNotNullOfOrNull { item ->
            snapshot.transfers.lastOrNull { it.peerId == item.first && it.fileName == item.second && it.direction == "receive" && it.status == "complete" }?.let { item to it }
        } ?: return
        expected.remove(arrived)
        runCatching {
            val uri = ReceivedFiles.savedUri(context, transfer.id)
                ?: FileProvider.getUriForFile(context, "${context.packageName}.files", File(snapshot.receiveDirectory, arrived.second))
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newUri(context.contentResolver, "OneConnect", uri))
            changes.received(uri.toString())
        }
    }

    fun changed(text: String, peers: List<Peer>): List<String> = changes.changed(text, peers)

    /** Before the helper watches for copies: these devices may get the next one, not what was copied before. */
    fun ready(peers: List<Peer>) = changes.ready(peers)

    /** A copy made in any app, from the helper. What a device sent here is never sent back. */
    fun send(text: String) {
        changed(text, ConnectionRepository.state.value.snapshot.peers).forEach { peer ->
            ConnectionRepository.launch { ConnectionRepository.sendText(peer, text, "clipboardSync") }
        }
    }

    private const val IMAGE_WAIT_MS = 120_000L
}

internal class ClipboardChanges {
    private var previous: String? = null
    private var recipients = emptySet<String>()
    fun received(text: String) { previous = text }
    fun ready(peers: List<Peer>) {
        if (previous == null) previous = ""
        recipients = peers.filter { it.paired && it.online && it.permissions.syncClipboard }.map { it.id }.toSet()
    }
    fun changed(text: String, peers: List<Peer>): List<String> {
        val enabled = peers.filter { it.paired && it.online && it.permissions.syncClipboard }.map { it.id }.toSet()
        val targets = if (previous != null && previous != text && text.isNotBlank() && text.toByteArray().size <= 32768) enabled.intersect(recipients) else emptySet()
        previous = text
        recipients = enabled
        return targets.toList()
    }
}
