package app.oneconnect.android

import kotlinx.serialization.json.decodeFromJsonElement
import org.junit.Assert.*
import org.junit.Test

class PairingFlowTest {
    private val selected = PairingRequest("selected-request", "selected-peer", "My laptop", "01234 56789")
    private val other = PairingRequest("other-request", "other-peer", "Other phone", "98765 43210")
    private val receipt = ConnectReceipt("selected-peer", "selected-session", "selected-request", false)
    private fun outgoing() = OutgoingConnection(1, "192.168.1.2:45454", receipt)

    @Test fun receiptRequiresItsIdentitySessionAndExplicitPairingResult() {
        val decoded = wireJson.decodeFromJsonElement<ConnectReceipt>(wireJson.parseToJsonElement(
            """{"peerId":"selected-peer","sessionId":"selected-session","pairingRequestId":"selected-request","paired":false}"""))
        assertEquals(receipt, decoded)
        assertEquals(ConnectReceipt("selected-peer", "selected-session", null, true),
            wireJson.decodeFromJsonElement<ConnectReceipt>(wireJson.parseToJsonElement(
                """{"peerId":"selected-peer","sessionId":"selected-session","pairingRequestId":null,"paired":true}""")))
        assertTrue(runCatching { wireJson.decodeFromJsonElement<ConnectReceipt>(wireJson.parseToJsonElement("""{"peerId":"selected-peer"}""")) }.isFailure)
    }

    @Test fun outgoingReceiptOwnsItsRequestRegardlessOfIncomingOrder() {
        val initial = AppState(running = true, outgoingConnection = outgoing())
        val state = initial.withPairingSnapshot(Snapshot(pairingRequests = listOf(other, selected)))
        assertEquals(selected, state.pairingRequestToDisplay())
        assertEquals(ConnectionPhase.WAITING, state.outgoingConnection!!.phase)
        assertEquals(selected, state.withPairingSnapshot(Snapshot(pairingRequests = listOf(selected, other))).pairingRequestToDisplay())
        assertEquals(state, state.selectIncomingPairing(other.id))
    }

    @Test fun pendingConnectionNeverDisplaysAnUnrelatedCode() {
        val state = AppState(running = true, snapshot = Snapshot(pairingRequests = listOf(other)),
            outgoingConnection = OutgoingConnection(1, "192.168.1.2:45454"))
        assertNull(state.pairingRequestToDisplay())
        assertEquals(state, state.selectIncomingPairing(other.id))
        assertEquals(ConnectionPhase.ENDED, state.interruptConnectingAttempt(1).outgoingConnection!!.phase)
        assertEquals(state, state.interruptConnectingAttempt(2))
        val validated = state.copy(outgoingConnection = outgoing()).withPairingSnapshot(Snapshot(pairingRequests = listOf(selected)))
        assertEquals(validated, validated.interruptConnectingAttempt(1))
    }

    @Test fun matchingRequestIdFromAnotherIdentityCannotReplaceTheReceipt() {
        val forged = other.copy(id = selected.id)
        val state = AppState(running = true, outgoingConnection = outgoing()).withPairingSnapshot(Snapshot(pairingRequests = listOf(forged)))
        assertNull(state.pairingRequestToDisplay())
        assertEquals(ConnectionPhase.ENDED, state.outgoingConnection!!.phase)
    }

    @Test fun disappearedRequestEndsInsteadOfSelectingAnIncomingRequestOrAnotherPairedPeer() {
        val initial = AppState(running = true, outgoingConnection = outgoing()).withPairingSnapshot(Snapshot(pairingRequests = listOf(selected, other)))
        val ended = initial.withPairingSnapshot(Snapshot(pairingRequests = listOf(other), peers = listOf(Peer(other.peerId, other.peerName, paired = true, online = true))))
        assertEquals(ConnectionPhase.ENDED, ended.outgoingConnection!!.phase)
        assertNull(ended.pairingRequestToDisplay())
        assertEquals(listOf(other), ended.snapshot.pairingRequests)
        assertEquals(ConnectionPhase.ENDED, ended.withPairingSnapshot(Snapshot(pairingRequests = listOf(selected, other))).outgoingConnection!!.phase)
    }

    @Test fun onlyTheReceiptsConfirmedOnlineIdentityCompletesPairingOrReconnect() {
        val peer = Peer(selected.peerId, selected.peerName, paired = true, online = true)
        assertEquals(ConnectionPhase.WAITING, outgoing().withSnapshot(Snapshot(peers = listOf(peer), pairingRequests = listOf(selected))).phase)
        assertEquals(ConnectionPhase.CONNECTED, outgoing().withSnapshot(Snapshot(peers = listOf(peer))).phase)
        val reconnect = outgoing().copy(receipt = receipt.copy(pairingRequestId = null, paired = true))
        assertEquals(ConnectionPhase.CONNECTED, reconnect.withSnapshot(Snapshot(peers = listOf(peer))).phase)
        assertEquals(ConnectionPhase.ENDED, reconnect.withSnapshot(Snapshot(peers = listOf(peer.copy(online = false)))).phase)
        assertEquals(ConnectionPhase.ENDED, reconnect.withSnapshot(Snapshot(peers = listOf(peer.copy(paired = false)))).phase)
    }

    @Test fun incomingRequestsRequireExplicitStableSelectionAndNeverFallBack() {
        val initial = AppState(running = true, snapshot = Snapshot(pairingRequests = listOf(other, selected)))
        assertNull(initial.pairingRequestToDisplay())
        val chosen = initial.selectIncomingPairing(selected.id)
        assertEquals(selected, chosen.pairingRequestToDisplay())
        assertEquals(selected, chosen.withPairingSnapshot(Snapshot(pairingRequests = listOf(selected, other))).pairingRequestToDisplay())
        val ended = chosen.withPairingSnapshot(Snapshot(pairingRequests = listOf(other)))
        assertNull(ended.pairingRequestToDisplay())
        assertEquals(selected.id, ended.incomingPairing!!.requestId)
        assertEquals(selected.peerName, ended.incomingPairing.peerName)
        assertNull(chosen.copy(running = false).pairingRequestToDisplay())
        assertNull(chosen.withPairingSnapshot(Snapshot(pairingRequests = listOf(other.copy(id = selected.id)))).pairingRequestToDisplay())
    }

    @Test fun stoppedReplacedOrSupersededConnectRepliesCannotPublishIntoTheCurrentFlow() {
        val reply = ConnectReplyOwner(4, 9, "service-one")
        assertTrue(reply.isCurrent(4, 9, "service-one", running = true))
        assertFalse(reply.isCurrent(4, 9, "service-one", running = false))
        assertFalse(reply.isCurrent(5, 9, "service-one", running = true))
        assertFalse(reply.isCurrent(4, 10, "service-one", running = true))
        assertFalse(reply.isCurrent(4, 9, "service-two", running = true))
    }

    @Test fun oldServiceStopAndDelayedRepliesCannotCommitOverAReplacement() {
        val lifecycle = ConnectLifecycle()
        var visible = "old service"
        lifecycle.engineStarted("old") { visible = "old service" }
        val oldReply = lifecycle.beginAttempt()
        lifecycle.engineStarted("replacement") { visible = "replacement service" }
        val replacementReply = lifecycle.beginAttempt()
        assertFalse(lifecycle.invalidateForOwner("old") { visible = "cleared by old stop" })
        assertFalse(lifecycle.commitIfCurrent(oldReply, { true }) { visible = "old pairing code" })
        assertEquals("replacement service", visible)
        assertTrue(lifecycle.commitIfCurrent(replacementReply, { true }) { visible = "replacement pairing code" })
        assertEquals("replacement pairing code", visible)
        assertTrue(lifecycle.invalidateForOwner("replacement") { visible = "stopping" })
        assertFalse(lifecycle.commitIfCurrent(replacementReply, { true }) { visible = "reopened after stop" })
        assertEquals("stopping", visible)
        lifecycle.engineStopped { visible = "stopped" }
        lifecycle.engineStarted("replacement") { visible = "new engine with same service token" }
        assertFalse(lifecycle.commitIfCurrent(replacementReply, { true }) { visible = "previous engine reopened" })
        assertEquals("new engine with same service token", visible)
    }
}
