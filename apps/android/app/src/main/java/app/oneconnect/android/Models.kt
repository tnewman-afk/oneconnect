package app.oneconnect.android

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

internal val wireJson = Json { ignoreUnknownKeys = true; encodeDefaults = true }

@Serializable data class LocalDevice(val id: String = "", val name: String = "This phone", val platform: String = "android", val deviceType: String = "phone", val port: Int = 45454)
@Serializable data class BatteryStatus(val level: Int, val charging: Boolean)
@Serializable data class RemoteBattery(val level: Int, val charging: Boolean, val updatedAt: Long = 0)
@Serializable data class PeerPermissions(val receiveFiles: Boolean = true, val receiveText: Boolean = true, val shareBattery: Boolean = false, val syncClipboard: Boolean = false, val shareLibrary: Boolean = false, val shareMedia: Boolean = false,
    val askFiles: Boolean = false)
/** "Pixel 9 wants to send report.pdf", waiting for Accept or Decline. */
@Serializable data class FileOffer(val id: String, val peerId: String, val fileName: String, val size: Long = 0, val offeredAt: Long = 0)
@Serializable data class Peer(val id: String, val name: String, val platform: String = "", val deviceType: String = "unknown", val address: String = "", val paired: Boolean = false, val online: Boolean = false, val lastSeen: Long = 0, val permissions: PeerPermissions = PeerPermissions(), val battery: RemoteBattery? = null,
    val presence: String = "offline", val rttMs: Int? = null, val via: String? = null, val grantsFromPeer: List<String>? = null)
@Serializable data class PairingRequest(val id: String, val peerId: String, val peerName: String, val verificationCode: String, val approvedLocally: Boolean = false)
@Serializable data class ConnectReceipt(val peerId: String, val sessionId: String, val pairingRequestId: String?, val paired: Boolean)
@Serializable data class Transfer(val id: String, val peerId: String, val fileName: String, val totalBytes: Long = 0, val transferredBytes: Long = 0, val direction: String = "", val status: String = "", val error: String? = null,
    /** Local start time in seconds; older engines omit it. */
    val startedAt: Long = 0)
@Serializable data class ReceivedMessage(val id: String, val peerId: String, val text: String, val kind: String = "text", val receivedAt: Long = 0,
    val direction: String = "receive", val delivery: String? = null)
@Serializable data class GrantRequest(val id: String, val peerId: String, val feature: String, val requestedAt: Long = 0)
@Serializable data class SharedItem(val id: String, val name: String, val size: Long, val photo: Boolean = false)
@Serializable data class RemoteLibrary(val peerId: String, val requestId: String = "", val items: List<SharedItem> = emptyList(), val nextOffset: Int? = null, val loading: Boolean = false, val error: String? = null)
@Serializable data class MediaStatus(val sessionId: String, val title: String = "", val artist: String = "", val playing: Boolean = false, val positionMs: Long = 0, val durationMs: Long = 0, val actions: List<String> = emptyList())
@Serializable data class RemoteMedia(val peerId: String, val status: MediaStatus, val updatedAt: Long, val error: String? = null)
@Serializable data class Snapshot(val localDevice: LocalDevice = LocalDevice(), val peers: List<Peer> = emptyList(), val pairingRequests: List<PairingRequest> = emptyList(), val transfers: List<Transfer> = emptyList(), val messages: List<ReceivedMessage> = emptyList(), val discoveryRunning: Boolean = false, val receiveDirectory: String = "", val localBattery: BatteryStatus? = null, val sharedItems: List<SharedItem> = emptyList(), val libraries: List<RemoteLibrary> = emptyList(), val media: List<RemoteMedia> = emptyList(),
    val grantRequests: List<GrantRequest> = emptyList(), val historyRetentionDays: Int = 7, val fileOffers: List<FileOffer> = emptyList()) {
    /** Text, links and clipboard items that arrived from other devices. */
    val received: List<ReceivedMessage> get() = messages.filter { it.direction != "send" }
}

data class QueuedFile(val id: String, val peerId: String, val peerName: String, val fileName: String, val status: String = "queued",
    val preparedBytes: Long = 0, val totalBytes: Long? = null, val transferId: String? = null, val error: String? = null)
data class SendQueueState(val files: List<QueuedFile> = emptyList(), val active: Boolean = false, val cancelling: Boolean = false) {
    fun receipt(): String {
        val parts = mutableListOf("${files.count { it.status == "complete" }} sent")
        files.count { it.status == "failed" }.takeIf { it > 0 }?.let { parts += "$it failed" }
        files.count { it.status == "interrupted" }.takeIf { it > 0 }?.let { parts += "$it interrupted" }
        files.count { it.status == "cancelled" }.takeIf { it > 0 }?.let { parts += "$it cancelled" }
        if (active) files.count { it.status in listOf("queued", "waiting", "waiting_device") }.takeIf { it > 0 }?.let { parts += "$it queued" }
        return parts.joinToString(" · ")
    }
}
data class AppState(val snapshot: Snapshot = Snapshot(), val running: Boolean = false, val busy: Boolean = false, val error: String? = null,
    val notice: String? = null, val sendQueue: SendQueueState = SendQueueState(),
    val outgoingConnection: OutgoingConnection? = null, val incomingPairing: IncomingPairing? = null)

fun formatBytes(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1024 * 1024 -> "${bytes / 1024} KB"
    bytes < 1024 * 1024 * 1024 -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / 1048576.0)
    else -> String.format(java.util.Locale.ROOT, "%.1f GB", bytes / 1073741824.0)
}

fun safeFileName(value: String): String {
    var name = value.substringAfterLast('/').substringAfterLast('\\')
        .replace(Regex("[\\p{Cntrl}<>:\"|?*]"), "_").trim().trim('.').ifBlank { "Shared file" }
    while (name.toByteArray(Charsets.UTF_8).size > 220) name = name.dropLast(1)
    if (name.lastOrNull()?.isHighSurrogate() == true) name = name.dropLast(1)
    if (name.substringBefore('.').uppercase(java.util.Locale.ROOT).matches(Regex("CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]"))) name = "_$name"
    return name.trimEnd('.', ' ').ifBlank { "Shared file" }
}

const val MAX_NAME_CHARACTERS = 64
const val NAME_RULE = "Use a name between 1 and 64 characters."

/** The engine's name rule: trimmed, 1–64 characters (code points), no control characters. */
fun validDeviceName(value: String): String? {
    val name = value.trim()
    val length = name.codePointCount(0, name.length)
    return name.takeIf { length in 1..MAX_NAME_CHARACTERS && name.none { it.isISOControl() } }
}

/** "seen 2 h ago" from a Unix time in seconds. */
fun seenAgo(lastSeen: Long, now: Long = System.currentTimeMillis() / 1000): String? {
    if (lastSeen <= 0) return null
    val seconds = (now - lastSeen).coerceAtLeast(0)
    return when {
        seconds < 60 -> "seen just now"
        seconds < 3600 -> "seen ${seconds / 60} min ago"
        seconds < 86_400 -> "seen ${seconds / 3600} h ago"
        else -> (seconds / 86_400).let { "seen $it ${if (it == 1L) "day" else "days"} ago" }
    }
}

fun Peer.status(running: Boolean, now: Long = System.currentTimeMillis() / 1000): String {
    if (!paired) return "Nearby"
    if (running && online) return rttMs?.let { "Connected · ${if (via == "tailscale") "Tailscale" else "Wi‑Fi"} · $it ms" } ?: "Connected"
    // A goodbye says why; otherwise all we know is when it was last seen.
    val label = when { !running -> "Offline"; presence == "paused" -> "Paused on $name"; presence == "asleep" -> "Asleep"; else -> "Offline" }
    return seenAgo(lastSeen, now)?.let { "$label · $it" } ?: label
}

/** Files, text, links and clipboard with one device, in one timeline. */
sealed interface ActivityEntry { val id: String; val peerId: String; val at: Long; val incoming: Boolean }
data class FileActivity(val transfer: Transfer, override val at: Long) : ActivityEntry {
    override val id get() = transfer.id
    override val peerId get() = transfer.peerId
    override val incoming get() = transfer.direction == "receive"
}
data class MessageActivity(val message: ReceivedMessage) : ActivityEntry {
    override val id get() = message.id
    override val peerId get() = message.peerId
    override val at get() = toMillis(message.receivedAt)
    override val incoming get() = message.direction != "send"
}
/** Engines report seconds; a few older paths used milliseconds. */
fun toMillis(time: Long): Long = if (time > 1_000_000_000_000L) time else time * 1000

/** Oldest first. Transfers from engines without a start time keep their order at the end. */
fun Snapshot.activity(peerId: String? = null): List<ActivityEntry> {
    val files = transfers.mapIndexed { index, transfer -> FileActivity(transfer, if (transfer.startedAt > 0) toMillis(transfer.startedAt) else Long.MAX_VALUE - transfers.size + index) }
    return (files + messages.map(::MessageActivity)).filter { peerId == null || it.peerId == peerId }.sortedBy { it.at }
}

/** Grant names shared with the engine and the desktop app. */
val FEATURES = listOf("files", "text", "battery", "clipboard", "media", "library")
fun PeerPermissions.allows(feature: String) = when (feature) {
    "files" -> receiveFiles; "text" -> receiveText; "battery" -> shareBattery
    "clipboard" -> syncClipboard; "media" -> shareMedia; "library" -> shareLibrary; else -> false
}
/** What the device last told us it allows; null when an older device hasn't said. */
fun Peer.allows(feature: String): Boolean? = grantsFromPeer?.contains(feature)
/** Recommended grants when adding a device, by whose it is (plan §12.1). */
fun trustDefaults(mine: Boolean): Map<String, Boolean> = FEATURES.associateWith { feature ->
    feature in if (mine) setOf("files", "text", "battery", "clipboard", "media") else setOf("files", "text")
}
/** A message that is only a web address is sent as a link. */
fun isLink(text: String): Boolean {
    val value = text.trim()
    if (value.isEmpty() || value.any { it.isWhitespace() }) return false
    val uri = runCatching { java.net.URI(value) }.getOrNull() ?: return false
    return uri.scheme?.lowercase() in setOf("http", "https") && !uri.host.isNullOrBlank()
}
const val MAX_SHARED_TEXT_BYTES = 32_768
fun shareableText(text: String) = text.isNotBlank() && text.toByteArray(Charsets.UTF_8).size <= MAX_SHARED_TEXT_BYTES

fun Transfer.isFinished(): Boolean = status.lowercase() in setOf("completed", "complete", "failed", "cancelled", "canceled")

fun requireManualAddress(value: String): String {
    val input = value.trim()
    require(input.isNotBlank() && !input.any { it.isWhitespace() } && !input.contains('/')) { "Enter an IP address and port, for example 192.168.1.5:45454." }
    val port = input.substringAfterLast(':', "").toIntOrNull()
    require(port != null && port in 1..65535) { "Include a port between 1 and 65535." }
    require(input.substringBeforeLast(':').isNotBlank()) { "Enter an IP address before the port." }
    val host = input.substringBeforeLast(':')
    val ipv4 = host.split('.').let { parts -> parts.size == 4 && parts.all { part -> part.isNotEmpty() && part.all(Char::isDigit) && part.toIntOrNull() in 0..255 } }
    val ipv6 = host.startsWith('[') && host.endsWith(']') && host.substring(1, host.length - 1).let { ':' in it && it.matches(Regex("[0-9a-fA-F:.]+")) }
    require(ipv4 || ipv6) { "Use a numeric IP address. Put IPv6 addresses in brackets." }
    return input
}
