package app.oneconnect.android

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Mirrors crates/core/src/events.rs. Each event is a keyed upsert or removal;
 * applying a batch in order turns the previous snapshot into the engine's.
 * Event types this build does not know are skipped.
 */
internal fun Snapshot.applyEvents(events: JsonArray): Snapshot {
    var next = this
    for (element in events) {
        val event = element.jsonObject
        fun text(key: String) = event.getValue(key).jsonPrimitive.content
        next = when (event["type"]?.jsonPrimitive?.content) {
            "localDevice" -> next.copy(localDevice = wireJson.decodeFromJsonElement(event.getValue("device")))
            "localBattery" -> next.copy(localBattery = event["status"]?.takeUnless { it is JsonNull }?.let { wireJson.decodeFromJsonElement<BatteryStatus>(it) })
            "discovery" -> next.copy(discoveryRunning = event.getValue("running").jsonPrimitive.boolean)
            "receiveDirectory" -> next.copy(receiveDirectory = text("path"))
            "sharedItems" -> next.copy(sharedItems = wireJson.decodeFromJsonElement(event.getValue("items")))
            "groups" -> next.copy(groups = wireJson.decodeFromJsonElement(event.getValue("groups")))
            "guestWindow" -> next.copy(guestUntil = (event["until"] as? JsonPrimitive)?.longOrNull)
            "peer" -> next.copy(peers = next.peers.upsert(wireJson.decodeFromJsonElement<Peer>(event.getValue("peer"))) { it.id })
            "peerRemoved" -> next.copy(peers = next.peers.filterNot { it.id == text("id") })
            "pairingRequest" -> next.copy(pairingRequests = next.pairingRequests.upsert(wireJson.decodeFromJsonElement<PairingRequest>(event.getValue("request"))) { it.id })
            "pairingRequestRemoved" -> next.copy(pairingRequests = next.pairingRequests.filterNot { it.id == text("id") })
            "transfer" -> next.copy(transfers = next.transfers.upsert(wireJson.decodeFromJsonElement<Transfer>(event.getValue("transfer"))) { it.id })
            "transferRemoved" -> next.copy(transfers = next.transfers.filterNot { it.id == text("id") })
            "message" -> next.copy(messages = next.messages.upsert(wireJson.decodeFromJsonElement<ReceivedMessage>(event.getValue("message"))) { it.id })
            "messageRemoved" -> next.copy(messages = next.messages.filterNot { it.id == text("id") })
            "grantRequest" -> next.copy(grantRequests = next.grantRequests.upsert(wireJson.decodeFromJsonElement<GrantRequest>(event.getValue("request"))) { it.id })
            "grantRequestRemoved" -> next.copy(grantRequests = next.grantRequests.filterNot { it.id == text("id") })
            "library" -> next.copy(libraries = next.libraries.upsert(wireJson.decodeFromJsonElement<RemoteLibrary>(event.getValue("library"))) { it.peerId })
            "libraryRemoved" -> next.copy(libraries = next.libraries.filterNot { it.peerId == text("peerId") })
            "media" -> next.copy(media = next.media.upsert(wireJson.decodeFromJsonElement<RemoteMedia>(event.getValue("media"))) { it.peerId })
            "mediaRemoved" -> next.copy(media = next.media.filterNot { it.peerId == text("peerId") })
            "status" -> next.copy(statuses = next.statuses.upsert(wireJson.decodeFromJsonElement<RemoteStatus>(event.getValue("status"))) { it.peerId })
            "statusRemoved" -> next.copy(statuses = next.statuses.filterNot { it.peerId == text("peerId") })
            "channel" -> next.copy(channels = next.channels.upsert(wireJson.decodeFromJsonElement<ChannelState>(event.getValue("state"))) { it.id })
            "channelRemoved" -> next.copy(channels = next.channels.filterNot { it.id == text("id") })
            "historyRetention" -> next.copy(historyRetentionDays = text("days").toInt())
            "fileOffer" -> next.copy(fileOffers = next.fileOffers.upsert(wireJson.decodeFromJsonElement<FileOffer>(event.getValue("offer"))) { it.id })
            "fileOfferRemoved" -> next.copy(fileOffers = next.fileOffers.filterNot { it.id == text("id") })
            "action" -> next.copy(actions = next.actions.upsert(wireJson.decodeFromJsonElement<DeviceAction>(event.getValue("action"))) { it.id })
            "actionRemoved" -> next.copy(actions = next.actions.filterNot { it.id == text("id") })
            else -> next
        }
    }
    return next
}

private inline fun <T> List<T>.upsert(item: T, key: (T) -> String): List<T> {
    val index = indexOfFirst { key(it) == key(item) }
    return if (index < 0) this + item else toMutableList().also { it[index] = item }
}

/** One pushed batch: a full snapshot when the caller was behind, else events. */
internal data class EngineBatch(val revision: Long, val snapshot: Snapshot)

internal fun decodeBatch(result: JsonObject, mirror: Snapshot?, since: Long): EngineBatch? {
    val revision = result.getValue("revision").jsonPrimitive.content.toLong()
    result["snapshot"]?.let { return EngineBatch(revision, wireJson.decodeFromJsonElement(it)) }
    val base = result["base"]?.jsonPrimitive?.content?.toLongOrNull()
    // Events only apply to the exact state they were computed from.
    if (mirror == null || base != since) return null
    return EngineBatch(revision, mirror.applyEvents(result["events"] as? JsonArray ?: JsonArray(emptyList())))
}
