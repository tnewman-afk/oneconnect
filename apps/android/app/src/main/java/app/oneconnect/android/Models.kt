package app.oneconnect.android

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

internal val wireJson = Json { ignoreUnknownKeys = true; encodeDefaults = true }

@Serializable data class LocalDevice(val id: String = "", val name: String = "This phone", // not interface text: the engine's name replaces it on start
    val platform: String = "android", val deviceType: String = "phone", val port: Int = 45454)
@Serializable data class BatteryStatus(val level: Int, val charging: Boolean)
@Serializable data class RemoteBattery(val level: Int, val charging: Boolean, val updatedAt: Long = 0)
@Serializable data class PeerPermissions(val receiveFiles: Boolean = true, val receiveText: Boolean = true, val shareBattery: Boolean = false, val syncClipboard: Boolean = false, val shareLibrary: Boolean = false, val shareMedia: Boolean = false,
    val askFiles: Boolean = false, val ringDevice: Boolean = false, val lockDevice: Boolean = false, val keepAwake: Boolean = false,
    val openLinks: Boolean = false, val shareStatus: Boolean = false, val shareNotifications: Boolean = false, val remoteInput: Boolean = false,
    val runCommands: Boolean = false, val sharePhotos: Boolean = false, val pauseForCalls: Boolean = false, val sendScreenshots: Boolean = false,
    /** Local only: say when its battery runs low (an automation). */
    val alertLowBattery: Boolean = false)
/** Below this a device opted in to the low-battery automation is announced. */
const val LOW_BATTERY = 15
/** The level when [now] takes an opted-in, discharging device below [LOW_BATTERY]; once per drop. */
fun lowBatteryNow(before: Peer?, now: Peer): Int? {
    fun low(peer: Peer?) = peer?.battery?.let { !it.charging && it.level < LOW_BATTERY } == true
    return now.battery?.level?.takeIf { now.permissions.alertLowBattery && low(now) && !low(before) }
}
/** A ring or keep-awake in progress; [incoming] when another device is doing it here. */
@Serializable data class DeviceAction(val id: String, val peerId: String, val kind: String, val incoming: Boolean, val since: Long = 0, val error: String? = null)
/** "Pixel 9 wants to send report.pdf", waiting for Accept or Decline. */
@Serializable data class FileOffer(val id: String, val peerId: String, val fileName: String, val size: Long = 0, val offeredAt: Long = 0,
    val files: Int? = null, /** A device that isn't paired, offering as a guest. */ val guestName: String? = null)
@Serializable data class Peer(val id: String, val name: String, val platform: String = "", val deviceType: String = "unknown", val address: String = "", val paired: Boolean = false, val online: Boolean = false, val lastSeen: Long = 0, val permissions: PeerPermissions = PeerPermissions(), val battery: RemoteBattery? = null,
    val presence: String = "offline", val rttMs: Int? = null, val via: String? = null, val grantsFromPeer: List<String>? = null,
    val capabilities: Map<String, Int>? = null)
/** [fromCode]: made by scanning a code, so one "Add …?" question replaces the comparison. */
@Serializable data class PairingRequest(val id: String, val peerId: String, val peerName: String, val verificationCode: String, val approvedLocally: Boolean = false,
    val fromCode: Boolean = false, val bluetoothAttempt: String? = null)
@Serializable data class ConnectReceipt(val peerId: String, val sessionId: String, val pairingRequestId: String?, val paired: Boolean)
@Serializable data class Transfer(val id: String, val peerId: String, val fileName: String, val totalBytes: Long = 0, val transferredBytes: Long = 0, val direction: String = "", val status: String = "", val error: String? = null,
    /** Local start time in seconds; older engines omit it. */
    val startedAt: Long = 0,
    /** A sent folder's id: equal to [id] on the folder's own row, the folder's id on its files' rows. */
    val folder: String? = null)
/** The row for a whole folder; it has no file of its own to open. */
val Transfer.isFolder get() = folder != null && folder == id
/** One file of a folder; Activity shows the folder instead. */
val Transfer.inFolder get() = folder != null && folder != id
@Serializable data class ReceivedMessage(val id: String, val peerId: String, val text: String, val kind: String = "text", val receivedAt: Long = 0,
    val direction: String = "receive", val delivery: String? = null)
@Serializable data class GrantRequest(val id: String, val peerId: String, val feature: String, val requestedAt: Long = 0)
@Serializable data class SharedItem(val id: String, val name: String, val size: Long, val photo: Boolean = false)
@Serializable data class RemoteLibrary(val peerId: String, val requestId: String = "", val items: List<SharedItem> = emptyList(), val nextOffset: Int? = null, val loading: Boolean = false, val error: String? = null)
/** A playback command from a device this phone lets control its media. */
@Serializable data class MediaCommand(val peerId: String, val sessionId: String, val action: String, val positionMs: Long = 0)
@Serializable data class MediaStatus(val sessionId: String, val title: String = "", val artist: String = "", val playing: Boolean = false, val positionMs: Long = 0, val durationMs: Long = 0, val actions: List<String> = emptyList())
@Serializable data class RemoteMedia(val peerId: String, val status: MediaStatus, val updatedAt: Long, val error: String? = null)
/** Signal (0-4), network, storage in bytes and ringer, shared with devices this phone allows. */
@Serializable data class PhoneStatus(val signal: Int? = null, val network: String? = null, val storageFree: Long? = null, val storageTotal: Long? = null, val ringer: String? = null,
    /** Do Not Disturb, for PCs that follow it (focus sync). */
    val dnd: Boolean? = null)
@Serializable data class RemoteStatus(val peerId: String, val status: PhoneStatus, val updatedAt: Long = 0)
/** State another device shares over a channel (crates/core/src/channel.rs); [id] is "peer/channel/key". */
@Serializable data class ChannelState(val id: String, val peerId: String, val channel: String, val key: String, val body: JsonElement = JsonNull, val updatedAt: Long = 0)
/** A request or reply from another device; [granted] when this phone allowed the sender this channel's grant. */
@Serializable data class ChannelMessage(val peerId: String, val channel: String, val key: String, val body: JsonElement = JsonNull, val granted: Boolean = false)
@Serializable data class DeviceGroup(val id: String, val name: String, val members: List<String> = emptyList())
/** What a send to a group did for one device. */
@Serializable data class GroupSend(val peerId: String, val id: String? = null, val error: String? = null)
@Serializable data class Snapshot(val localDevice: LocalDevice = LocalDevice(), val peers: List<Peer> = emptyList(), val pairingRequests: List<PairingRequest> = emptyList(), val transfers: List<Transfer> = emptyList(), val messages: List<ReceivedMessage> = emptyList(), val discoveryRunning: Boolean = false, val receiveDirectory: String = "", val localBattery: BatteryStatus? = null, val sharedItems: List<SharedItem> = emptyList(), val libraries: List<RemoteLibrary> = emptyList(), val media: List<RemoteMedia> = emptyList(),
    val grantRequests: List<GrantRequest> = emptyList(), val historyRetentionDays: Int = 7, val fileOffers: List<FileOffer> = emptyList(),
    val actions: List<DeviceAction> = emptyList(), val statuses: List<RemoteStatus> = emptyList(), val channels: List<ChannelState> = emptyList(),
    /** This phone's own groups of paired devices. */
    val groups: List<DeviceGroup> = emptyList(),
    /** While devices that aren't paired may send here: when it ends, in seconds. */
    val guestUntil: Long? = null) {
    /** One piece of state [peerId] shares over [channel]. */
    fun channel(peerId: String, channel: String, key: String): JsonElement? = channels.find { it.peerId == peerId && it.channel == channel && it.key == key }?.body
    /** Text, links and clipboard items that arrived from other devices. */
    val received: List<ReceivedMessage> get() = messages.filter { it.direction != "send" }
}

data class QueuedFile(val id: String, val peerId: String, val peerName: String, val fileName: String, val status: String = "queued",
    val preparedBytes: Long = 0, val totalBytes: Long? = null, val transferId: String? = null, val error: UiText? = null)
data class SendQueueState(val files: List<QueuedFile> = emptyList(), val active: Boolean = false, val cancelling: Boolean = false) {
    /** In the desktop batch panel's words: delivered, failed, to check, stopped, remaining. */
    fun receipt(): UiText {
        val parts = mutableListOf(uiText(R.string.batch_delivered, files.count { it.status == "complete" }))
        files.count { it.status == "failed" }.takeIf { it > 0 }?.let { parts += uiText(R.string.batch_failed, it) }
        files.count { it.status == "interrupted" }.takeIf { it > 0 }?.let { parts += uiText(R.string.batch_to_check, it) }
        files.count { it.status == "cancelled" }.takeIf { it > 0 }?.let { parts += uiText(R.string.batch_stopped_count, it) }
        if (active) files.count { it.status in listOf("queued", "waiting", "waiting_device") }.takeIf { it > 0 }?.let { parts += uiText(R.string.batch_remaining, it) }
        return UiText.Joined(parts)
    }
}
data class AppState(val snapshot: Snapshot = Snapshot(), val running: Boolean = false, val busy: Boolean = false, val error: UiText? = null,
    val notice: UiText? = null, val sendQueue: SendQueueState = SendQueueState(),
    val outgoingConnection: OutgoingConnection? = null, val incomingPairing: IncomingPairing? = null)

fun formatBytes(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1024 * 1024 -> "${bytes / 1024} KB"
    bytes < 1024 * 1024 * 1024 -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / 1048576.0)
    else -> String.format(java.util.Locale.ROOT, "%.1f GB", bytes / 1073741824.0)
}

fun safeFileName(value: String): String {
    var name = value.substringAfterLast('/').substringAfterLast('\\')
        .replace(Regex("[\\p{Cntrl}<>:\"|?*]"), "_").trim().trim('.').ifBlank { FALLBACK_FILE_NAME }
    while (name.toByteArray(Charsets.UTF_8).size > 220) name = name.dropLast(1)
    if (name.lastOrNull()?.isHighSurrogate() == true) name = name.dropLast(1)
    if (name.substringBefore('.').uppercase(java.util.Locale.ROOT).matches(Regex("CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]"))) name = "_$name"
    return name.trimEnd('.', ' ').ifBlank { FALLBACK_FILE_NAME }
}
/** A provider that gives no name. */
const val FALLBACK_FILE_NAME = "Shared file" // not interface text: a file name on both devices

const val MAX_NAME_CHARACTERS = 64
val NAME_RULE = uiText(R.string.settings_name_rule, MAX_NAME_CHARACTERS)

/** The engine's name rule: trimmed, 1–64 characters (code points), no control characters. */
fun validDeviceName(value: String): String? {
    val name = value.trim()
    val length = name.codePointCount(0, name.length)
    return name.takeIf { length in 1..MAX_NAME_CHARACTERS && name.none { it.isISOControl() } }
}

/** "seen 2 h ago" from a Unix time in seconds. */
fun seenAgo(lastSeen: Long, now: Long = System.currentTimeMillis() / 1000): UiText? {
    if (lastSeen <= 0) return null
    val seconds = (now - lastSeen).coerceAtLeast(0)
    return when {
        seconds < 60 -> uiText(R.string.status_seen_now)
        seconds < 3600 -> uiText(R.string.status_seen_minutes, seconds / 60)
        seconds < 86_400 -> uiText(R.string.status_seen_hours, seconds / 3600)
        else -> UiText.Plural(R.plurals.status_seen_days, (seconds / 86_400).toInt())
    }
}

fun Peer.status(running: Boolean, now: Long = System.currentTimeMillis() / 1000): UiText {
    if (!paired) return uiText(R.string.nearby_title)
    if (running && online) return rttMs?.let { uiText(when (via) { "tailscale" -> R.string.status_connected_tailscale; "bluetooth" -> R.string.status_connected_bluetooth; else -> R.string.status_connected_wifi }, it) }
        ?: uiText(R.string.status_connected)
    // A goodbye says why; otherwise all we know is when it was last seen.
    val label = when {
        !running -> uiText(R.string.status_offline)
        presence == "paused" -> uiText(R.string.status_paused_on, name)
        presence == "asleep" -> uiText(R.string.status_asleep)
        else -> uiText(R.string.status_offline)
    }
    return seenAgo(lastSeen, now)?.let { uiText(R.string.status_with_seen, label, it) } ?: label
}

/** "Android phone", "Windows PC", or whichever part is known; as the desktop app words it. */
fun deviceTypeLabel(type: String?, platform: String?): UiText {
    val os = platform.orEmpty().lowercase().let { p ->
        when { "android" in p -> R.string.platform_android; "windows" in p -> R.string.platform_windows; "linux" in p -> R.string.platform_linux; else -> null }
    }
    val kind = when (type) {
        "phone" -> R.string.device_type_phone; "tablet" -> R.string.device_type_tablet; "laptop" -> R.string.device_type_laptop
        "desktop" -> R.string.device_type_desktop; "tv" -> R.string.device_type_tv; else -> null
    }
    return when {
        os != null && kind != null -> uiText(R.string.device_type_with_platform, uiText(os), uiText(kind))
        else -> uiText(os ?: kind ?: R.string.device_type_unknown)
    }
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
    val files = transfers.filterNot { it.inFolder }.mapIndexed { index, transfer -> FileActivity(transfer, if (transfer.startedAt > 0) toMillis(transfer.startedAt) else Long.MAX_VALUE - transfers.size + index) }
    return (files + messages.map(::MessageActivity)).filter { peerId == null || it.peerId == peerId }.sortedBy { it.at }
}

/** Grant names shared with the engine and the desktop app. */
val FEATURES = listOf("files", "text", "battery", "clipboard", "media", "library", "status", "notifications", "photos", "input", "commands", "ring", "lock", "awake", "open")
/** Things one device asks another to do; a phone can only be rung. */
val ACTIONS = listOf("ring", "lock", "awake", "open")
val PHONE_ACTIONS = listOf("ring")
fun PeerPermissions.allows(feature: String) = when (feature) {
    "files" -> receiveFiles; "text" -> receiveText; "battery" -> shareBattery
    "clipboard" -> syncClipboard; "media" -> shareMedia; "library" -> shareLibrary
    "ring" -> ringDevice; "lock" -> lockDevice; "awake" -> keepAwake; "open" -> openLinks; "status" -> shareStatus; "notifications" -> shareNotifications; "photos" -> sharePhotos
    "input" -> remoteInput; "commands" -> runCommands; else -> false
}
/** What only a PC can let another device do. */
val PC_ONLY = listOf("commands")
/** What this phone can let another device do: everything but locking, keeping awake and quick actions. Input here means typing (the OneConnect keyboard). */
val PHONE_GRANTS = FEATURES.filter { (it !in ACTIONS || it in PHONE_ACTIONS) && it !in PC_ONLY }
/** What a phone can also allow while the Shizuku helper runs (HelperFeatures). */
val HELPER_GRANTS = listOf("lock", "open")
/** Grants only the device that has the thing can offer: a phone its status, notifications and photos, a PC its input and quick actions. */
private val SHARED_BY_OWNER = setOf("status", "notifications", "photos", "input", "commands")
/** Whether the other device's OneConnect can do this at all (older builds and phones can't lock). */
fun Peer.supports(feature: String) = when (feature) {
    in SHARED_BY_OWNER -> capabilities?.containsKey("$feature.share") == true
    else -> feature !in ACTIONS || capabilities?.containsKey(feature) == true
}
/** What the device last told us it allows; null when an older device hasn't said. */
fun Peer.allows(feature: String): Boolean? = grantsFromPeer?.contains(feature)
/** Recommended grants when adding a device, by whose it is (plan §12.1). */
fun trustDefaults(mine: Boolean): Map<String, Boolean> = FEATURES.associateWith { feature ->
    feature in if (mine) setOf("files", "text", "battery", "clipboard", "media", "ring", "status") else setOf("files", "text")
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
    ensure(input.isNotBlank() && !input.any { it.isWhitespace() } && !input.contains('/'), R.string.phone_address_format)
    val port = input.substringAfterLast(':', "").toIntOrNull()
    ensure(port != null && port in 1..65535, R.string.phone_address_port)
    ensure(input.substringBeforeLast(':').isNotBlank(), R.string.phone_address_host)
    val host = input.substringBeforeLast(':')
    val ipv4 = host.split('.').let { parts -> parts.size == 4 && parts.all { part -> part.isNotEmpty() && part.all(Char::isDigit) && part.toIntOrNull() in 0..255 } }
    val ipv6 = host.startsWith('[') && host.endsWith(']') && host.substring(1, host.length - 1).let { ':' in it && it.matches(Regex("[0-9a-fA-F:.]+")) }
    ensure(ipv4 || ipv6, R.string.phone_address_numeric)
    return input
}
