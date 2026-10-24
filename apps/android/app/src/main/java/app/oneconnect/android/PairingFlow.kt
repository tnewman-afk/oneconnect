package app.oneconnect.android

enum class ConnectionPhase { CONNECTING, WAITING, CONNECTED, ENDED }

data class OutgoingConnection(val attemptId: Long, val address: String,
    val receipt: ConnectReceipt? = null, val phase: ConnectionPhase = ConnectionPhase.CONNECTING,
    val peerName: String? = null, val failure: String? = null, val fromScan: Boolean = false)

data class IncomingPairing(val requestId: String, val peerId: String, val peerName: String)

/** The endpoint's authenticated identity and request, never the first item in a poll. */
internal fun OutgoingConnection.withSnapshot(snapshot: Snapshot): OutgoingConnection {
    if (phase == ConnectionPhase.ENDED || receipt == null) return this
    val request = snapshot.pairingRequests.find { it.id == receipt.pairingRequestId && it.peerId == receipt.peerId }
    val peer = snapshot.peers.find { it.id == receipt.peerId }
    return when {
        !receipt.paired && request != null -> copy(phase = ConnectionPhase.WAITING, peerName = request.peerName)
        peer?.paired == true && peer.online -> copy(phase = ConnectionPhase.CONNECTED, peerName = peer.name)
        else -> copy(phase = ConnectionPhase.ENDED, peerName = peer?.name ?: peerName,
            failure = "This connection has ended. Try again when both devices are ready.")
    }
}

internal fun AppState.withPairingSnapshot(snapshot: Snapshot): AppState = copy(
    snapshot = snapshot,
    outgoingConnection = outgoingConnection?.withSnapshot(snapshot),
)

internal fun AppState.pairingRequestToDisplay(): PairingRequest? {
    if (!running) return null
    val outgoing = outgoingConnection
    if (outgoing != null) {
        if (outgoing.phase != ConnectionPhase.WAITING) return null
        val receipt = outgoing.receipt ?: return null
        return snapshot.pairingRequests.find { it.id == receipt.pairingRequestId && it.peerId == receipt.peerId }
    }
    val selected = incomingPairing ?: return null
    return snapshot.pairingRequests.find { it.id == selected.requestId && it.peerId == selected.peerId }
}

internal fun AppState.selectIncomingPairing(requestId: String): AppState {
    if (!running || outgoingConnection != null) return this
    val request = snapshot.pairingRequests.find { it.id == requestId } ?: return this
    return copy(incomingPairing = IncomingPairing(request.id, request.peerId, request.peerName))
}

internal fun AppState.interruptConnectingAttempt(attemptId: Long): AppState {
    val outgoing = outgoingConnection ?: return this
    if (outgoing.attemptId != attemptId || outgoing.phase != ConnectionPhase.CONNECTING || outgoing.receipt != null) return this
    return copy(outgoingConnection = outgoing.copy(phase = ConnectionPhase.ENDED,
        failure = "This connection was interrupted. Try again when both devices are ready."))
}

/** Invalidated before stop waits on JNI, and whenever a replacement engine starts. */
internal data class ConnectReplyOwner(val engineGeneration: Long, val attemptId: Long, val serviceOwner: String?) {
    fun isCurrent(engineGeneration: Long, attemptId: Long, serviceOwner: String?, running: Boolean): Boolean =
        running && this.engineGeneration == engineGeneration && this.attemptId == attemptId && this.serviceOwner == serviceOwner
}

/** Short state transactions only; never hold this lock while waiting on native work. */
internal class ConnectLifecycle {
    private val lock = Any()
    private var engineGeneration = 0L
    private var attemptId = 0L
    private var owner: String? = null

    fun engineStarted(serviceOwner: String?, commit: () -> Unit) = synchronized(lock) {
        engineGeneration++
        attemptId++
        owner = serviceOwner
        commit()
    }

    fun engineStopped(commit: () -> Unit) = synchronized(lock) {
        engineGeneration++
        attemptId++
        owner = null
        commit()
    }

    fun beginAttempt(): ConnectReplyOwner = synchronized(lock) {
        ConnectReplyOwner(engineGeneration, ++attemptId, owner)
    }

    fun isOwnedBy(serviceOwner: String?): Boolean = synchronized(lock) { owner == serviceOwner }

    fun isCurrent(reply: ConnectReplyOwner, running: Boolean): Boolean = synchronized(lock) {
        reply.isCurrent(engineGeneration, attemptId, owner, running)
    }

    fun commitIfCurrent(reply: ConnectReplyOwner, running: () -> Boolean, commit: () -> Unit): Boolean = synchronized(lock) {
        if (!reply.isCurrent(engineGeneration, attemptId, owner, running())) return@synchronized false
        commit()
        true
    }

    fun invalidateForOwner(serviceOwner: String?, commit: () -> Unit): Boolean = synchronized(lock) {
        if (serviceOwner != null && serviceOwner != owner) return@synchronized false
        attemptId++
        commit()
        true
    }
}
