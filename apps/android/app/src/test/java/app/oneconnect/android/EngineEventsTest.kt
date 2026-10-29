package app.oneconnect.android

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.*
import org.junit.Test

class EngineEventsTest {
    private val base = Snapshot(peers = listOf(Peer("pc", "Laptop", paired = true)))
    private fun events(json: String): JsonArray = wireJson.parseToJsonElement(json).jsonArray

    @Test fun groupsFollowTheEngine() {
        val grouped = base.applyEvents(events("""[{"type":"groups","groups":[{"id":"g1","name":"Home","members":["pc"]}]}]"""))
        assertEquals(listOf(DeviceGroup("g1", "Home", listOf("pc"))), grouped.groups)
        assertTrue(grouped.applyEvents(events("""[{"type":"groups","groups":[]}]""")).groups.isEmpty())
    }

    @Test fun offersAndHistoryRetentionFollowTheEngine() {
        val asked = base.applyEvents(events("""[
            {"type":"fileOffer","offer":{"id":"o","peerId":"pc","fileName":"report.pdf","size":2048,"offeredAt":5}},
            {"type":"historyRetention","days":30},
            {"type":"peer","peer":{"id":"pc","name":"Laptop","paired":true,"permissions":{"receiveFiles":true,"askFiles":true}}}
        ]"""))
        assertEquals("report.pdf", asked.fileOffers.single().fileName)
        assertEquals(30, asked.historyRetentionDays)
        assertTrue(asked.peers.single().permissions.askFiles)
        assertTrue(asked.applyEvents(events("""[{"type":"fileOfferRemoved","id":"o"}]""")).fileOffers.isEmpty())
    }

    @Test fun ringsAndKeepAwakesFollowTheEngineAndCapabilitiesDecide() {
        val ringing = base.applyEvents(events("""[
            {"type":"action","action":{"id":"in:pc:ring","peerId":"pc","kind":"ring","incoming":true,"since":3}},
            {"type":"peer","peer":{"id":"pc","name":"Laptop","paired":true,"capabilities":{"ring":1,"lock":1},"permissions":{"ringDevice":true}}}
        ]"""))
        assertEquals("ring", ringing.actions.single().kind)
        assertTrue(ringing.actions.single().incoming)
        val pc = ringing.peers.single()
        assertTrue(pc.permissions.ringDevice && pc.supports("ring") && pc.supports("lock") && !pc.supports("awake"))
        assertTrue(pc.supports("files"))
        assertTrue(ringing.applyEvents(events("""[{"type":"actionRemoved","id":"in:pc:ring"}]""")).actions.isEmpty())
        // A phone can be rung and typed on, but never locked or kept awake.
        assertEquals(listOf("files", "text", "battery", "clipboard", "media", "library", "status", "notifications", "photos", "input", "ring"), PHONE_GRANTS)
        assertTrue(trustDefaults(mine = true).getValue("ring") && !trustDefaults(mine = false).getValue("ring"))
    }

    @Test fun eventsUpsertAndRemoveByKeyInOrder() {
        val next = base.applyEvents(events("""[
            {"type":"peer","peer":{"id":"pc","name":"Thomas's ThinkPad","paired":true,"online":true,"presence":"connected","rttMs":4}},
            {"type":"peer","peer":{"id":"tv","name":"Living room"}},
            {"type":"message","message":{"id":"m","peerId":"pc","text":"hi","kind":"text","receivedAt":1}},
            {"type":"message","message":{"id":"s","peerId":"pc","text":"out","kind":"text","receivedAt":2,"direction":"send","delivery":"delivered"}},
            {"type":"grantRequest","request":{"id":"g","peerId":"pc","feature":"library","requestedAt":3}},
            {"type":"localDevice","device":{"id":"me","name":"Pixel 9","platform":"android","deviceType":"phone","port":45454}},
            {"type":"peerRemoved","id":"tv"},
            {"type":"somethingNewer","value":1}
        ]"""))
        assertEquals(listOf("Thomas's ThinkPad"), next.peers.map { it.name })
        assertEquals(uiText(R.string.status_connected_wifi, 4), next.peers.single().status(running = true))
        assertEquals(listOf("m"), next.received.map { it.id })
        assertEquals("delivered", next.messages.last().delivery)
        assertEquals("library", next.grantRequests.single().feature)
        assertEquals("Pixel 9", next.localDevice.name)
        assertEquals("Laptop", base.peers.single().name)
    }

    @Test fun eventsApplyOnlyToTheStateTheyWereComputedFrom() {
        val result = wireJson.parseToJsonElement("""{"base":4,"revision":5,"events":[{"type":"discovery","running":true}]}""").jsonObject
        assertNull(decodeBatch(result, base, since = 3))
        assertNull(decodeBatch(result, null, since = 4))
        val batch = decodeBatch(result, base, since = 4)!!
        assertEquals(5L, batch.revision)
        assertTrue(batch.snapshot.discoveryRunning)
        val resync = wireJson.parseToJsonElement("""{"revision":9,"snapshot":{"discoveryRunning":true}}""").jsonObject
        assertEquals(9L, decodeBatch(resync, null, since = -1)!!.revision)
    }

    @Test fun aGoodbyeExplainsWhyADeviceIsOffline() {
        val paused = Peer("pc", "Laptop", paired = true, presence = "paused", lastSeen = 0)
        assertEquals(uiText(R.string.status_paused_on, "Laptop"), paused.status(running = true))
        assertEquals(uiText(R.string.status_asleep), paused.copy(presence = "asleep").status(running = true))
    }
}
