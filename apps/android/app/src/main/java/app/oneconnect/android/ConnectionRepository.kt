package app.oneconnect.android

import android.content.Context
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import kotlinx.coroutines.ensureActive
import kotlinx.serialization.json.*
import java.io.File
import java.util.UUID
import kotlin.coroutines.coroutineContext

object ConnectionRepository {
    private val mutable = MutableStateFlow(AppState())
    val state = mutable.asStateFlow()
    private val nativeGate = EngineStateGate()
    private var owner: String? = null
    private val staged = OutgoingFileStore()
    private var coldStartCleaned = false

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
                "name" to JsonPrimitive(preferences.getString("device_name", defaultPhoneName()) ?: defaultPhoneName()),
                "platform" to JsonPrimitive("android"),
                "port" to JsonPrimitive(listenPort),
                "bindAddress" to JsonPrimitive("0.0.0.0"),
            ).forEach { (key, value) -> put(key, value) }
        }
        withContext(Dispatchers.IO) {
            nativeGate.readAndCommit(read = {
                runCatching {
                    if (!coldStartCleaned) {
                        runCatching { OutgoingFileStore.clearAbandoned(File(context.cacheDir, "outgoing")) }
                        coldStartCleaned = true
                    }
                    DeviceIdentityVault.load(context).use { identity ->
                        val response = wireJson.parseToJsonElement(NativeBridge.startWithIdentity(config.toString(), identity.certificate, identity.privateKey)).jsonObject
                        response["error"]?.jsonPrimitive?.contentOrNull?.let { error(it) }
                        wireJson.decodeFromJsonElement<Snapshot>(response.getValue("result"))
                    }
                }
            }, commit = { result ->
                result.onSuccess { snapshot ->
                    owner = serviceOwner
                    mutable.update { it.copy(running = true, snapshot = snapshot, error = null) }
                    staged.completeFrom(snapshot.transfers)
                }.onFailure { error ->
                    if (error !is kotlinx.coroutines.CancellationException) {
                        mutable.update { it.copy(error = error.message ?: "Could not start connections.") }
                    }
                    throw error
                }
            })
        }
    }

    suspend fun refresh() = withContext(Dispatchers.IO) {
        nativeGate.readAndCommit(read = {
            runCatching {
                if (mutable.value.running) wireJson.decodeFromJsonElement<Snapshot>(callLocked("snapshot")) else null
            }
        }, commit = { result ->
            result.onSuccess { snapshot ->
                if (snapshot != null) {
                    mutable.update { it.copy(snapshot = snapshot) }
                    staged.completeFrom(snapshot.transfers)
                }
            }.onFailure { error ->
                if (error is kotlinx.coroutines.CancellationException) throw error
                mutable.update { it.copy(error = error.message ?: "Connection interrupted.") }
            }
        })
    }

    suspend fun stop(serviceOwner: String? = null) = withContext(Dispatchers.IO) {
        nativeGate.transaction {
            if (serviceOwner != null && owner != serviceOwner) return@transaction
            runCatching { NativeBridge.transact("{\"action\":\"stop\"}") }
            owner = null
            staged.engineStopped()
            mutable.update { it.copy(running = false, snapshot = it.snapshot.copy(discoveryRunning = false, peers = it.snapshot.peers.map { peer -> peer.copy(online = false) })) }
        }
    }

    suspend fun command(action: String, vararg fields: Pair<String, String>) {
        execute {
            call(action, fields.associate { it.first to JsonPrimitive(it.second) })
            refresh()
        }
    }

    suspend fun rename(context: Context, name: String) {
        require(name.trim().length in 1..64) { "Use a name between 1 and 64 characters." }
        execute {
            call("rename", mapOf("name" to JsonPrimitive(name.trim())))
            context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putString("device_name", name.trim()).apply()
            refresh()
        }
    }

    suspend fun sendText(peerId: String, text: String) = execute {
        require(text.isNotBlank()) { "Add some text to send." }
        require(text.toByteArray().size <= 32 * 1024) { "Text is too long. Share it as a file instead." }
        call("sendText", mapOf("peerId" to JsonPrimitive(peerId), "text" to JsonPrimitive(text)))
        mutable.update { it.copy(notice = "Text sent") }
        refresh()
    }

    /** SAF providers may not expose a filesystem path. Copy through a 64 KiB buffer, never a byte array of the whole file. */
    suspend fun sendFile(context: Context, peerId: String, uri: Uri) = execute {
        withContext(Dispatchers.IO) {
            var displayName = "Shared file"
            var size: Long? = null
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }?.let { displayName = cursor.getString(it) ?: displayName }
                    cursor.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 && !cursor.isNull(it) }?.let { size = cursor.getLong(it) }
                }
            }
            val directory = File(context.cacheDir, "outgoing").apply { mkdirs() }
            val reserve = 32L * 1024 * 1024
            require(size == null || size!! <= directory.usableSpace - reserve) { "There isn't enough free space to prepare this file." }
            require(size == null || size!! <= 10L * 1024 * 1024 * 1024) { "Files can be up to 10 GB for now." }
            val uniqueDirectory = File(directory, UUID.randomUUID().toString()).apply { mkdirs() }
            val file = File(uniqueDirectory, safeFileName(displayName))
            var dispatched = false
            try {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    file.outputStream().use { output ->
                        val buffer = ByteArray(64 * 1024)
                        var written = 0L
                        val budget = minOf(directory.usableSpace - reserve, 10L * 1024 * 1024 * 1024)
                        while (true) {
                            coroutineContext.ensureActive()
                            val count = input.read(buffer)
                            if (count < 0) break
                            written += count
                            require(written <= budget) { "This file is larger than the available storage." }
                            output.write(buffer, 0, count)
                        }
                    }
                } ?: error("This file could not be opened. Choose it again.")
                val caller = coroutineContext
                withContext(NonCancellable) {
                    nativeGate.transaction {
                        caller.ensureActive()
                        val request = buildJsonObject { put("action", "sendFile"); put("peerId", peerId); put("path", file.absolutePath) }
                        val response = wireJson.parseToJsonElement(NativeBridge.transact(request.toString())).jsonObject
                        response["error"]?.jsonPrimitive?.contentOrNull?.let { error(it) }
                        val id = response.getValue("result").jsonPrimitive.content
                        // Transfer ownership before cancellation can discard the JNI result.
                        staged.accept(id, file)
                        dispatched = true
                    }
                }
                mutable.update { it.copy(notice = "Sending ${safeFileName(displayName)}") }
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

    private suspend fun execute(operation: suspend () -> Unit) {
        mutable.update { it.copy(busy = true, error = null) }
        try { operation() }
        catch (error: kotlinx.coroutines.CancellationException) { throw error }
        catch (error: Exception) { mutable.update { it.copy(error = error.message ?: "Something went wrong. Try again.") } }
        finally { mutable.update { it.copy(busy = false) } }
    }

    fun clearMessage() { mutable.update { it.copy(error = null, notice = null) } }

    private fun defaultPhoneName() = if (Build.MODEL.startsWith("sdk_") || Build.FINGERPRINT.startsWith("generic")) "Android phone" else Build.MODEL
}
