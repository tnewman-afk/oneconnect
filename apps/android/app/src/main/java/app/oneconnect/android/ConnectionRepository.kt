package app.oneconnect.android

import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.net.Uri
import android.provider.OpenableColumns
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.*
import java.io.File
import java.util.UUID
import kotlin.coroutines.coroutineContext

object ConnectionRepository {
    private val mutable = MutableStateFlow(AppState())
    val state = mutable.asStateFlow()
    private val nativeGate = EngineStateGate()
    private val connectLifecycle = ConnectLifecycle()
    private val staged = OutgoingFileStore()
    private var coldStartCleaned = false
    private val operationLock = Any()
    private var activeOperations = 0
    private val queueScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private data class SelectedFile(val context: Context, val peerId: String, val uri: Uri, val expiresAt: Long, val releaseGrant: Boolean)
    private val fileQueue = OutgoingFileQueue<SelectedFile>(queueScope,
        dispatch = { selection, progress, dispatched -> prepareAndDispatch(selection.context, selection.peerId, selection.uri, progress, dispatched, selection.expiresAt, durable = true) },
        onFinished = { files -> releaseFileGrants(files) },
        awaitTransfer = { id -> waitForTransfer(id) },
        cancelTransfer = { id -> call("cancelTransfer", mapOf("transferId" to JsonPrimitive(id))); refresh() },
        publish = { queue -> mutable.update {
            it.copy(sendQueue = queue,
                notice = if (it.sendQueue.active && !queue.active) queue.receipt() else it.notice)
        } },
    )

    private fun callLocked(action: String, fields: Map<String, JsonElement> = emptyMap()): JsonElement {
        val request = buildJsonObject { put("action", action); fields.forEach { (key, value) -> put(key, value) } }
        val response = wireJson.parseToJsonElement(NativeBridge.transact(request.toString())).jsonObject
        response["error"]?.jsonPrimitive?.contentOrNull?.let { error(it) }
        return response["result"] ?: JsonNull
    }

    private suspend fun call(action: String, fields: Map<String, JsonElement> = emptyMap()): JsonElement = withContext(Dispatchers.IO) {
        nativeGate.transaction { callLocked(action, fields) }
    }

    suspend fun start(context: Context, serviceOwner: String? = null, listenPort: Int = 45454) {
        val preferences = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)
        // Keep received files private; the engine publishes verified files atomically
        // without replacing existing content.
        val received = File(context.filesDir, "received")
        received.mkdirs()
        val config = buildJsonObject {
            put("action", "start")
            mapOf(
                "storageDir" to JsonPrimitive(File(context.filesDir, "engine").absolutePath),
                "receiveDir" to JsonPrimitive(received.absolutePath),
                // Only a first-run default: the engine keeps the chosen name itself.
                "name" to JsonPrimitive(preferences.getString("device_name", null)?.let(::validDeviceName) ?: defaultPhoneName(context)),
                "platform" to JsonPrimitive("android"),
                "deviceType" to JsonPrimitive(deviceType(context)),
                "port" to JsonPrimitive(listenPort),
                "portAttempts" to JsonPrimitive(if (listenPort == 45454) 10 else 1),
                "bindAddress" to JsonPrimitive("0.0.0.0"),
            ).forEach { (key, value) -> put(key, value) }
        }
        withContext(Dispatchers.IO) {
            nativeGate.readAndCommit(read = {
                runCatching {
                    if (!coldStartCleaned) {
                        runCatching { OutgoingFileStore.clearAbandoned(File(context.cacheDir, "outgoing")) }
                        OutgoingFileStore.removeTree(File(context.cacheDir, "outgoing-extra").toPath())
                    }
                    DeviceIdentityVault.load(context).use { identity ->
                        val response = wireJson.parseToJsonElement(NativeBridge.startWithIdentity(config.toString(), identity.certificate, identity.privateKey)).jsonObject
                        response["error"]?.jsonPrimitive?.contentOrNull?.let { error(it) }
                        val initial = wireJson.decodeFromJsonElement<Snapshot>(response.getValue("result"))
                        if (!coldStartCleaned) {
                            val pending = wireJson.decodeFromJsonElement<Map<String, String>>(callLocked("pendingSendSources"))
                            runCatching { staged.recover(OutgoingTrees.durableRoot(context), pending) }
                            coldStartCleaned = true
                        }
                        initial
                    }
                }
            }, commit = { result ->
                result.onSuccess { snapshot ->
                    connectLifecycle.engineStarted(serviceOwner) {
                        mutable.update { it.copy(running = true, snapshot = snapshot, error = null, outgoingConnection = null, incomingPairing = null) }
                    }
                    staged.completeFrom(snapshot.transfers)
                }.onFailure { error ->
                    if (error !is kotlinx.coroutines.CancellationException) {
                        mutable.update { it.copy(error = error.toUiText(R.string.phone_start_failed)) }
                    }
                    throw error
                }
            })
        }
    }

    /** The engine state last pushed by [pumpEvents], and its revision. */
    @Volatile private var mirror: Snapshot? = null
    @Volatile private var mirrorRevision = -1L
    @Volatile private var pumping = false

    /**
     * Push instead of polling: block in native code until engine state
     * changes, then publish it. Runs on its own IO thread for as long as
     * connections run; the native wait does not hold the engine gate.
     */
    private val channelFlow = MutableSharedFlow<ChannelMessage>(extraBufferCapacity = 256)
    private val requestFlow = MutableSharedFlow<PhoneRequest>(extraBufferCapacity = 16)
    /** Requests to lock this phone or open a link, already checked against the grant. */
    internal val phoneRequests: SharedFlow<PhoneRequest> = requestFlow.asSharedFlow()
    private val mediaCommandFlow = MutableSharedFlow<MediaCommand>(extraBufferCapacity = 32)
    /** Playback commands for this phone's player. */
    val mediaCommands: SharedFlow<MediaCommand> = mediaCommandFlow.asSharedFlow()
    /** Requests and replies from other devices over channels; see crates/core/src/channel.rs. */
    val channelMessages: SharedFlow<ChannelMessage> = channelFlow.asSharedFlow()

    /** Whether a connected device is allowed to see something of this phone; nothing is read on a timer for nobody. */
    fun watched(allowed: (PeerPermissions) -> Boolean): Flow<Boolean> =
        state.map { it.snapshot.peers.any { peer -> peer.paired && peer.online && allowed(peer.permissions) } }.distinctUntilChanged()

    suspend fun pumpEvents() = withContext(Dispatchers.IO) {
        pumping = true
        try {
            while (isActive && mutable.value.running) {
                val since = mirrorRevision
                val response = wireJson.parseToJsonElement(NativeBridge.awaitEvents(since, 60_000)).jsonObject
                if (response["error"] != null) {
                    if (!mutable.value.running) break
                    delay(500)
                    continue
                }
                val result = response.getValue("result").jsonObject
                (result["mediaCommands"] as? JsonArray)?.forEach { element ->
                    runCatching { wireJson.decodeFromJsonElement<MediaCommand>(element) }.getOrNull()?.let(mediaCommandFlow::tryEmit)
                }
                val batch = decodeBatch(result, mirror, since)
                if (batch == null) { mirrorRevision = -1L; continue }
                val changed = batch.snapshot != mirror
                mirror = batch.snapshot
                mirrorRevision = batch.revision
                if (changed) {
                    mutable.update { it.withPairingSnapshot(batch.snapshot) }
                    staged.completeFrom(batch.snapshot.transfers)
                }
                // A revocation may arrive in the same batch as buffered input.
                // Evaluate actions only after committing this batch's grants.
                (result["messages"] as? JsonArray)?.forEach { element ->
                    runCatching { wireJson.decodeFromJsonElement<ChannelMessage>(element) }.getOrNull()?.let(::onChannelMessage)
                }
                (result["lockRequests"] as? JsonArray)?.forEach { peer -> requestFlow.tryEmit(PhoneRequest(peer.jsonPrimitive.content, "lock")) }
                (result["openRequests"] as? JsonArray)?.forEach { link ->
                    val request = link.jsonObject
                    requestFlow.tryEmit(PhoneRequest(request.getValue("peerId").jsonPrimitive.content, "open", request.getValue("url").jsonPrimitive.content))
                }
            }
        } finally {
            pumping = false
            mirror = null
            mirrorRevision = -1L
        }
    }

    suspend fun refresh() = withContext(Dispatchers.IO) {
        // While the pump runs it delivers every change, and in order.
        if (pumping) return@withContext
        nativeGate.readAndCommit(read = {
            runCatching {
                if (mutable.value.running) wireJson.decodeFromJsonElement<Snapshot>(callLocked("snapshot")) else null
            }
        }, commit = { result ->
            result.onSuccess { snapshot ->
                if (snapshot != null) {
                    mutable.update { it.withPairingSnapshot(snapshot) }
                    staged.completeFrom(snapshot.transfers)
                }
            }.onFailure { error ->
                if (error is kotlinx.coroutines.CancellationException) throw error
                mutable.update { it.copy(error = error.toUiText(R.string.phone_connection_lost)) }
            }
        })
    }

    /** A previous service cannot publish readings into a replacement service's engine. */
    internal suspend fun updateLocalBattery(status: BatteryStatus?, serviceOwner: String): Boolean = withContext(Dispatchers.IO) {
        nativeGate.transaction {
            if (!mutable.value.running || !connectLifecycle.isOwnedBy(serviceOwner)) return@transaction false
            try {
                callLocked("updateBattery", mapOf("status" to (status?.let { wireJson.encodeToJsonElement(it) } ?: JsonNull)))
                // The pump delivers the change; a full snapshot every heartbeat is wasted work.
                if (pumping) return@transaction true
                val snapshot = wireJson.decodeFromJsonElement<Snapshot>(callLocked("snapshot"))
                mutable.update { it.withPairingSnapshot(snapshot) }
                staged.completeFrom(snapshot.transfers)
                true
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                // A failed native update does not turn the previous reading into current data.
                mutable.update { it.copy(snapshot = it.snapshot.copy(localBattery = null)) }
                false
            }
        }
    }

    /** This phone's signal, network, storage and ringer, for devices it allows to see them. */
    internal suspend fun updateLocalStatus(status: PhoneStatus, serviceOwner: String): Boolean = withContext(Dispatchers.IO) {
        nativeGate.transaction {
            if (!mutable.value.running || !connectLifecycle.isOwnedBy(serviceOwner)) return@transaction false
            runCatching { callLocked("updateStatus", mapOf("status" to wireJson.encodeToJsonElement(status))) }.isSuccess
        }
    }

    /** Work that outlives the screen that started it, such as a channel request. */
    internal fun launch(block: suspend CoroutineScope.() -> Unit) = queueScope.launch(block = block)

    /** A short message for the person, wherever they are in the app. */
    fun notice(text: UiText) = mutable.update { it.copy(notice = text) }

    private fun onChannelMessage(message: ChannelMessage) {
        // A quick action's outcome is said here, wherever the person is.
        if (message.channel == "commands" && message.key == "result") {
            val body = message.body as? JsonObject
            val id = (body?.get("id") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val error = (body?.get("error") as? JsonPrimitive)?.contentOrNull
            val peer = mutable.value.snapshot.peers.find { it.id == message.peerId }?.name.orEmpty()
            val name = commandLabel(mutable.value.snapshot, message.peerId, id)
            mutable.update { it.copy(notice = if (error == null) uiText(R.string.command_done, name, peer) else uiText(R.string.command_failed, name, error)) }
        }
        channelFlow.tryEmit(message)
    }

    /** What this phone is playing, for devices it lets control its media; null when nothing is. */
    suspend fun updateLocalMedia(status: MediaStatus?): Boolean = withContext(Dispatchers.IO) {
        if (!mutable.value.running) return@withContext false
        runCatching { nativeGate.transaction { callLocked("updateMedia", mapOf("status" to (status?.let { wireJson.encodeToJsonElement(it) } ?: JsonNull))) } }.isSuccess
    }

    suspend fun finishMediaCommand(command: MediaCommand, error: String?) = withContext(Dispatchers.IO) {
        if (mutable.value.running) runCatching { nativeGate.transaction {
            callLocked("finishMediaCommand", mapOf("command" to wireJson.encodeToJsonElement(command), "error" to (error?.let(::JsonPrimitive) ?: JsonNull)))
        } }
    }

    /** Share one piece of this phone's state with devices it allows; null stops sharing it. */
    suspend fun channelSet(channel: String, key: String, body: JsonElement?): Boolean = withContext(Dispatchers.IO) {
        if (!mutable.value.running) return@withContext false
        runCatching { nativeGate.transaction { callLocked("channelSet", mapOf("channel" to JsonPrimitive(channel), "key" to JsonPrimitive(key), "body" to (body ?: JsonNull))) } }.isSuccess
    }

    /** A request or reply to one device; false when it isn't connected or allowed. */
    suspend fun channelSend(peerId: String, channel: String, key: String, body: JsonElement): Boolean = withContext(Dispatchers.IO) {
        if (!mutable.value.running) return@withContext false
        runCatching { nativeGate.transaction { callLocked("channelSend", mapOf("peerId" to JsonPrimitive(peerId), "channel" to JsonPrimitive(channel), "key" to JsonPrimitive(key), "body" to body)) } }.isSuccess
    }

    /** What this phone can do only while its helper runs, such as locking the screen. */
    suspend fun setFeatures(features: List<String>): Boolean = withContext(Dispatchers.IO) {
        if (!mutable.value.running) return@withContext false
        runCatching { nativeGate.transaction { callLocked("setFeatures", mapOf("features" to JsonArray(features.map(::JsonPrimitive)))) } }.isSuccess
    }

    /** Tells a device its lock or open request was done, or why it wasn't. */
    suspend fun finishAction(peerId: String, kind: String, error: String?) = withContext(Dispatchers.IO) {
        if (mutable.value.running) runCatching { nativeGate.transaction { callLocked("finishAction", mapOf("peerId" to JsonPrimitive(peerId), "kind" to JsonPrimitive(kind), "error" to JsonPrimitive(error))) } }
    }

    /** Whether Bluetooth stays connected beside Wi‑Fi to take over at once (BluetoothLink). */
    suspend fun setDualLinks(on: Boolean) = withContext(Dispatchers.IO) {
        if (mutable.value.running) runCatching { nativeGate.transaction { callLocked("setDualLinks", mapOf("on" to JsonPrimitive(on))) } }
    }

    /** A loopback port and token for handing a Bluetooth connection to the engine (BluetoothLink). */
    suspend fun bluetoothBridge(dialed: Boolean, attempt: String?): Pair<Int, String>? = withContext(Dispatchers.IO) {
        if (!mutable.value.running) return@withContext null
        runCatching {
            val reply = nativeGate.transaction { callLocked("bluetoothBridge", mapOf("dialed" to JsonPrimitive(dialed), "attempt" to JsonPrimitive(attempt))) }.jsonObject
            reply.getValue("port").jsonPrimitive.int to reply.getValue("token").jsonPrimitive.content
        }.getOrNull()
    }

    /** Tell the engine the network changed so it announces and dials at once. */
    suspend fun networkChanged() = withContext(Dispatchers.IO) {
        if (mutable.value.running) runCatching { nativeGate.transaction { callLocked("networkChanged") } }
    }

    /** [reason] is "paused" when the person pauses connections, so devices say so. */
    suspend fun stop(serviceOwner: String? = null, reason: String = "quit"): Boolean {
        // A pending native connect must not reopen its dialog after Disconnect was requested.
        connectLifecycle.invalidateForOwner(serviceOwner) {
            mutable.update { it.copy(outgoingConnection = null, incomingPairing = null, error = null) }
        }
        return withContext(Dispatchers.IO) {
            nativeGate.transaction {
                if (serviceOwner != null && !connectLifecycle.isOwnedBy(serviceOwner)) return@transaction true
                try {
                    commitConfirmedStop(NativeBridge.transact(buildJsonObject { put("action", "stop"); put("reason", reason) }.toString())) {
                        fileQueue.cancel()
                        staged.engineStopped()
                        connectLifecycle.engineStopped {
                            mutable.update { it.copy(running = false, outgoingConnection = null, incomingPairing = null,
                                snapshot = it.snapshot.copy(discoveryRunning = false, localBattery = null, guestUntil = null, fileOffers = emptyList(),
                                    peers = it.snapshot.peers.map { peer -> peer.copy(online = false, battery = null) })) }
                        }
                    }
                    true
                } catch (error: Throwable) {
                    if (error is CancellationException) throw error
                    mutable.update { it.copy(error = uiText(R.string.phone_disconnect_failed)) }
                    false
                }
            }
        }
    }

    /** Connect and register the exact authenticated receipt before any poll can select a request. */
    suspend fun connect(address: String) {
        connectRequest(address, false)
    }

    /** Show my code: a fresh single-use invitation for this phone's addresses. */
    suspend fun createInvitation(endpoints: List<String>): PairingCode {
        ensure(endpoints.isNotEmpty(), R.string.phone_network_hint)
        return wireJson.decodeFromJsonElement(PairingCode.serializer(), call("createInvitation", mapOf("endpoints" to JsonPrimitive(endpoints.joinToString(",")))))
    }
    suspend fun revokeInvitation(id: String) { runCatching { call("revokeInvitation", mapOf("invitationId" to JsonPrimitive(id))) } }
    fun revokeInvitationLater(id: String) { queueScope.launch { revokeInvitation(id) } }

    suspend fun connectInvitation(payload: String) {
        connectRequest(payload, true)
    }

    private suspend fun connectRequest(input: String, fromScan: Boolean) {
        val replyOwner = connectLifecycle.beginAttempt()
        val attemptId = replyOwner.attemptId
        fun current() = connectLifecycle.isCurrent(replyOwner, mutable.value.running)
        execute(publishErrorIf = { current() }) {
            val value = if (fromScan) requirePairingCode(input) else requireManualAddress(input)
            val endpoint = if (fromScan) "" else value // A scan shows its own wording.
            if (!connectLifecycle.commitIfCurrent(replyOwner, { mutable.value.running }) {
                mutable.update { it.copy(outgoingConnection = OutgoingConnection(attemptId, endpoint, fromScan = fromScan), incomingPairing = null) }
            }) return@execute
            try { withContext(Dispatchers.IO) {
                nativeGate.transaction {
                    if (!current()) return@transaction
                    try {
                        val receipt = wireJson.decodeFromJsonElement<ConnectReceipt>(callLocked(
                            if (fromScan) "connectInvitation" else "connect",
                            mapOf((if (fromScan) "payload" else "address") to JsonPrimitive(value))))
                        ensure(receipt.peerId.isNotBlank() && receipt.sessionId.isNotBlank() &&
                            (if (receipt.paired) receipt.pairingRequestId == null else !receipt.pairingRequestId.isNullOrBlank()),
                            R.string.phone_connect_incomplete)
                        if (!current()) return@transaction
                        val snapshot = wireJson.decodeFromJsonElement<Snapshot>(callLocked("snapshot"))
                        connectLifecycle.commitIfCurrent(replyOwner, { mutable.value.running }) {
                            mutable.update { state ->
                                if (state.outgoingConnection?.attemptId != attemptId) state
                                else state.copy(outgoingConnection = state.outgoingConnection.copy(receipt = receipt)).withPairingSnapshot(snapshot)
                            }
                        }
                        staged.completeFrom(snapshot.transfers)
                    } catch (error: Exception) {
                        if (error is CancellationException) throw error
                        connectLifecycle.commitIfCurrent(replyOwner, { mutable.value.running }) {
                            mutable.update { state ->
                                if (state.outgoingConnection?.attemptId != attemptId) state
                                else state.copy(outgoingConnection = state.outgoingConnection.copy(phase = ConnectionPhase.ENDED,
                                    failure = error.toUiText(R.string.phone_connect_failed)))
                            }
                        }
                        throw error
                    }
                }
            } } catch (cancelled: CancellationException) {
                connectLifecycle.commitIfCurrent(replyOwner, { mutable.value.running }) {
                    mutable.update { it.interruptConnectingAttempt(attemptId) }
                }
                throw cancelled
            }
        }
    }

    fun selectPairingRequest(requestId: String) { mutable.update { it.selectIncomingPairing(requestId) } }

    fun dismissConnectionFlow() {
        connectLifecycle.invalidateForOwner(null) {
            mutable.update { it.copy(outgoingConnection = null, incomingPairing = null, error = null) }
        }
    }

    suspend fun command(action: String, vararg fields: Pair<String, String>) {
        if (action == "connect") { connect(fields.firstOrNull { it.first == "address" }?.second.orEmpty()); return }
        execute {
            call(action, fields.associate { it.first to JsonPrimitive(it.second) })
            if (action == "requestAction" && fields.any { it == "kind" to "lock" }) {
                val peer = fields.firstOrNull { it.first == "peerId" }?.second
                val name = mutable.value.snapshot.peers.find { it.id == peer }?.name.orEmpty()
                mutable.update { it.copy(notice = uiText(R.string.device_lock_sent, name)) }
            }
            if (action == "rejectPairing") {
                val rejected = fields.firstOrNull { it.first == "requestId" }?.second
                mutable.update { state -> state.copy(
                    outgoingConnection = state.outgoingConnection.takeUnless { it?.receipt?.pairingRequestId == rejected },
                    incomingPairing = state.incomingPairing.takeUnless { it?.requestId == rejected },
                ) }
            }
            refresh()
        }
    }

    suspend fun rename(context: Context, name: String) {
        execute {
            val valid = validDeviceName(name) ?: throw UiTextException(NAME_RULE)
            call("rename", mapOf("name" to JsonPrimitive(valid)))
            // The engine is the single source of truth for this phone's name.
            context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().remove("device_name").apply()
            refresh()
        }
    }

    /** Ring, lock or keep awake another device (`active`), or stop. */
    suspend fun requestAction(peerId: String, kind: String, active: Boolean) = execute {
        call("requestAction", mapOf("peerId" to JsonPrimitive(peerId), "kind" to JsonPrimitive(kind), "active" to JsonPrimitive(active)))
        if (kind == "lock") {
            val name = mutable.value.snapshot.peers.find { it.id == peerId }?.name.orEmpty()
            mutable.update { it.copy(notice = uiText(R.string.device_lock_sent, name)) }
        }
        refresh()
    }

    /** Stop a ring or keep-awake that another device started here. */
    suspend fun stopAction(peerId: String, kind: String) = execute {
        call("stopAction", mapOf("peerId" to JsonPrimitive(peerId), "kind" to JsonPrimitive(kind)))
        refresh()
    }

    /** Group changes and sends (groups.rs). A send says how many devices it reached. */
    suspend fun group(action: String, fields: Map<String, JsonElement>) = execute {
        val result = call(action, fields)
        if (action == "sendTextToGroup") {
            val sends = wireJson.decodeFromJsonElement<List<GroupSend>>(result)
            val reached = sends.count { it.id != null && it.error == null }
            val failure = sends.firstNotNullOfOrNull { it.error }
            mutable.update { it.copy(notice = UiText.Joined(listOfNotNull(UiText.Plural(R.plurals.group_sent, reached), failure?.let(UiText::Raw)))) }
        }
        refresh()
    }

    suspend fun sendText(peerId: String, text: String, kind: String = "text") = execute {
        ensure(text.isNotBlank(), R.string.phone_text_empty)
        ensure(text.toByteArray().size <= 32 * 1024, R.string.phone_text_too_long)
        call("sendText", mapOf("peerId" to JsonPrimitive(peerId), "text" to JsonPrimitive(text), "kind" to JsonPrimitive(kind)))
        mutable.update { it.copy(notice = when (kind) { "clipboardSync" -> it.notice; "text", "link" -> uiText(R.string.phone_text_sent); else -> uiText(R.string.phone_clipboard_sent) }) }
        refresh()
    }

    suspend fun publishFiles(context: Context, files: List<Uri>) = execute {
        ensure(files.size <= 32, R.string.phone_choose_up_to, 32)
        withContext(Dispatchers.IO) {
            for (uri in files) {
                ensure(uri.scheme == "content", R.string.phone_choose_from_picker)
                var name = FALLBACK_FILE_NAME
                context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                    if (cursor.moveToFirst()) name = cursor.getString(0) ?: name
                }
                val directory = File(context.cacheDir, "library-${UUID.randomUUID()}").apply { mkdirs() }
                val file = File(directory, safeFileName(name))
                try {
                    context.contentResolver.openInputStream(uri)?.use { input ->
                        file.outputStream().use { output ->
                            val buffer = ByteArray(64 * 1024)
                            var written = 0L
                            val budget = minOf(directory.usableSpace / 2 - 32L * 1024 * 1024, 10L * 1024 * 1024 * 1024)
                            while (true) {
                                coroutineContext.ensureActive()
                                val count = input.read(buffer)
                                if (count < 0) break
                                written += count
                                ensure(written <= budget, R.string.phone_library_no_space)
                                output.write(buffer, 0, count)
                            }
                        }
                    } ?: throw UiTextException(uiText(R.string.phone_library_unreadable))
                    call("publishFile", mapOf("path" to JsonPrimitive(file.absolutePath)))
                } finally { file.delete(); directory.delete() }
                refresh()
            }
        }
        mutable.update { it.copy(notice = uiText(R.string.phone_library_added)) }
    }

    @Synchronized fun enqueueFiles(context: Context, peerId: String, selected: List<Uri>) {
        val files = selected.filter { it.scheme == "content" }.distinct()
        val peer = mutable.value.snapshot.peers.find { it.id == peerId && it.paired }
        val error = when {
            !mutable.value.running || peer == null -> uiText(R.string.phone_need_paired_device)
            fileQueue.active -> uiText(R.string.phone_finish_queue)
            files.isEmpty() -> uiText(R.string.phone_choose_file)
            files.size > OutgoingFileQueue.MAX_FILES -> uiText(R.string.phone_choose_up_to, OutgoingFileQueue.MAX_FILES)
            else -> null
        }
        if (error != null) { mutable.update { it.copy(error = error) }; return }
        val resolver = context.contentResolver
        val retained = resolver.persistedUriPermissions.filter { it.isReadPermission }.map { it.uri }.toSet()
        val deadline = SystemClock.elapsedRealtime() + FILE_QUEUE_LIFETIME_MS
        val selections = files.map { uri ->
            val acquired = uri !in retained && runCatching {
                resolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }.isSuccess // Share targets may offer a temporary grant only.
            SelectedFile(context.applicationContext, peerId, uri, deadline, acquired)
        }
        if (!fileQueue.submit(peerId, peer!!.name, selections)) {
            releaseFileGrants(selections)
            mutable.update { it.copy(error = uiText(R.string.phone_finish_queue)) }
        }
    }

    private fun releaseFileGrants(files: List<SelectedFile>) {
        files.filter { it.releaseGrant }.forEach { selection -> runCatching {
            selection.context.contentResolver.releasePersistableUriPermission(selection.uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } }
    }

    fun cancelFileQueue() { fileQueue.cancel() }

    private suspend fun waitForTransfer(id: String): Transfer = mutable.map { state ->
        state.snapshot.transfers.firstOrNull { it.id == id && it.isFinished() }.also {
            if (it == null && !state.running) throw CancellationException("connections stopped")
        }
    }.first { it != null }!!

    private suspend fun waitForOutgoingCapacity(peerId: String, expiresAt: Long, onWaiting: (String) -> Unit) {
        awaitOutgoingCapacity(mutable, peerId, expiresAt - SystemClock.elapsedRealtime(), onWaiting)
    }

    /** SAF providers may not expose a path. Keep one staged source, with bounded, throttled preparation progress. */
    private suspend fun prepareAndDispatch(context: Context, peerId: String, uri: Uri,
        progress: (FilePreparation) -> Unit, onDispatched: (String) -> Unit, expiresAt: Long = SystemClock.elapsedRealtime() + FILE_QUEUE_LIFETIME_MS,
        durable: Boolean = false) {
        withContext(Dispatchers.IO) {
            progress(FilePreparation("", status = "waiting"))
            waitForOutgoingCapacity(peerId, expiresAt) { progress(FilePreparation("", status = it)) }
            var displayName = FALLBACK_FILE_NAME
            var size: Long? = null
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }?.let { displayName = cursor.getString(it) ?: displayName }
                    cursor.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 && !cursor.isNull(it) }?.let { size = cursor.getLong(it).takeIf { bytes -> bytes >= 0 } }
                }
            }
            displayName = safeFileName(displayName)
            progress(FilePreparation(displayName, totalBytes = size))
            // Automatic photo/library responses stay ephemeral. Only the person's
            // own queued copies may survive a process restart.
            val directory = (if (durable) OutgoingTrees.durableRoot(context) else File(context.cacheDir, "outgoing")).apply { mkdirs() }
            val reserve = 32L * 1024 * 1024
            ensure(size == null || size!! <= directory.usableSpace - reserve, R.string.phone_no_space_to_prepare)
            ensure(size == null || size!! <= 10L * 1024 * 1024 * 1024, R.string.phone_file_too_large)
            val uniqueDirectory = File(directory, UUID.randomUUID().toString()).apply { mkdirs() }
            val file = File(uniqueDirectory, safeFileName(displayName))
            var dispatched = false
            try {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    file.outputStream().use { output ->
                        val buffer = ByteArray(64 * 1024)
                        var written = 0L
                        var lastProgress = System.nanoTime()
                        val budget = minOf(directory.usableSpace - reserve, 10L * 1024 * 1024 * 1024)
                        while (true) {
                            coroutineContext.ensureActive()
                            val count = input.read(buffer)
                            if (count < 0) break
                            written += count
                            ensure(written <= budget, R.string.phone_file_exceeds_storage)
                            output.write(buffer, 0, count)
                            val now = System.nanoTime()
                            if (now - lastProgress >= 250_000_000L) {
                                progress(FilePreparation(displayName, written, size))
                                lastProgress = now
                            }
                        }
                        progress(FilePreparation(displayName, written, written))
                    }
                } ?: throw UiTextException(uiText(R.string.phone_file_unreadable))
                val caller = coroutineContext
                while (!dispatched) {
                    waitForOutgoingCapacity(peerId, expiresAt) { progress(FilePreparation(displayName, file.length(), file.length(), it)) }
                    withContext(NonCancellable) {
                        nativeGate.transaction {
                            caller.ensureActive()
                            // Other senders may have filled capacity since the last service poll.
                            val snapshot = try { wireJson.decodeFromJsonElement<Snapshot>(callLocked("snapshot")) }
                            catch (error: Exception) { throw FileQueueStoppedException(error.toUiText(R.string.phone_connections_unavailable)) }
                            mutable.update { it.withPairingSnapshot(snapshot) }
                            staged.completeFrom(snapshot.transfers)
                            if (SystemClock.elapsedRealtime() >= expiresAt) throw FileQueueExpiredException()
                            if (hasOutgoingCapacity(snapshot, peerId)) {
                                caller.ensureActive()
                                val id = try { callLocked("sendFile", mapOf("peerId" to JsonPrimitive(peerId), "path" to JsonPrimitive(file.absolutePath))).jsonPrimitive.content }
                                catch (error: Exception) { throw FileQueueStoppedException(error.toUiText(R.string.phone_transfer_not_started)) }
                                // Register both source ownership and queue ownership before cancellation can discard the result.
                                staged.accept(id, file)
                                dispatched = true
                                onDispatched(id)
                            }
                        }
                    }
                    if (!dispatched) progress(FilePreparation(displayName, file.length(), file.length(), "waiting"))
                }
                refresh()
            } catch (error: Throwable) {
                if (!dispatched) {
                    file.delete()
                    uniqueDirectory.delete()
                }
                throw error
            }
        }
    }

    suspend fun sendFile(context: Context, peerId: String, uri: Uri) = execute {
        prepareAndDispatch(context, peerId, uri, {}, {})
    }

    /** A whole folder, with its structure, to a device that takes folders. */
    suspend fun sendFolder(context: Context, peerId: String, tree: Uri) = execute {
        dispatchCopy("sendFolder", "peerId", peerId) { OutgoingTrees.stageFolder(context, tree) }
    }

    /** One file to a device that isn't paired but is open to guests (guest.rs). */
    suspend fun sendAsGuest(context: Context, address: String, uri: Uri) = execute {
        val copy = dispatchCopy("sendAsGuest", "address", address) { OutgoingTrees.stageFile(context, uri) }
        mutable.update { it.copy(notice = uiText(R.string.guest_sent, copy.name)) }
    }

    private suspend fun dispatchCopy(action: String, field: String, target: String, stage: suspend () -> File): File =
        withContext(Dispatchers.IO) {
            val copy = stage()
            try {
                nativeGate.transaction {
                    val id = callLocked(action, mapOf(field to JsonPrimitive(target), "path" to JsonPrimitive(copy.path))).jsonPrimitive.content
                    staged.accept(id, copy)
                }
            } catch (error: Throwable) {
                OutgoingFileStore.removeTree(copy.toPath())
                copy.parentFile?.delete()
                throw error
            }
            copy
        }

    private suspend fun execute(publishErrorIf: () -> Boolean = { true }, operation: suspend () -> Unit) {
        synchronized(operationLock) {
            activeOperations++
            mutable.update { it.copy(busy = true, error = null) }
        }
        try { operation() }
        catch (error: kotlinx.coroutines.CancellationException) { throw error }
        catch (error: Exception) { mutable.update {
            if (publishErrorIf()) it.copy(error = error.toUiText(R.string.error_generic)) else it
        } }
        finally {
            synchronized(operationLock) {
                activeOperations--
                mutable.update { it.copy(busy = activeOperations > 0) }
            }
        }
    }

    fun clearMessage() { mutable.update { it.copy(error = null, notice = null) } }

    /** The name the owner gave this phone in system settings, never a model code. */
    private fun defaultPhoneName(context: Context): String {
        val tablet = deviceType(context) == "tablet"
        val owner = runCatching { android.provider.Settings.Global.getString(context.contentResolver, android.provider.Settings.Global.DEVICE_NAME) }.getOrNull()
        // Build.MODEL can be a code such as 2509FPN0BC, so it is never used.
        return validDeviceName(owner.orEmpty()) ?: context.getString(if (tablet) R.string.phone_default_tablet_name else R.string.phone_default_name)
    }

    private fun deviceType(context: Context) =
        if (context.resources.configuration.smallestScreenWidthDp >= 600) "tablet" else "phone"
}
