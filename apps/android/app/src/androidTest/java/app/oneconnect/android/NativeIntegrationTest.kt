package app.oneconnect.android

import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.withContext
import androidx.core.content.FileProvider
import kotlinx.serialization.json.*
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.security.MessageDigest
import kotlin.coroutines.coroutineContext

/** Debug test only. Pairing approval requires a code compared and written by the test operator. */
@RunWith(AndroidJUnit4::class)
class NativeIntegrationTest {
    @Test fun localPeerRoundTrip() = runBlocking<Unit> {
        val args = InstrumentationRegistry.getArguments()
        val address = args.getString("peerAddress")
        assumeTrue("Supply -e peerAddress numeric-ip:port to exercise a real peer", !address.isNullOrBlank())
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val approval = File(context.filesDir, "test-approved-code").apply { delete() }
        val output = File(context.filesDir, "integration-result.json").apply { delete() }
        val controllerComplete = File(context.filesDir, "test-controller-complete").apply { delete() }
        val batteryGrant = File(context.filesDir, "test-battery-grant").apply { delete() }
        val batteryScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val batteryOwner = java.util.UUID.randomUUID().toString()
        var batteryObserver: BatteryObserver? = null
        val bidirectional = args.getString("bidirectional") == "true"
        val sentinelBytes = "OneConnect generated collision fixture".toByteArray(Charsets.UTF_8)
        var sentinel: File? = null
        val outgoingSources = mutableListOf<File>()
        try {
            // adb reverse reserves the fixture's port; this phone listens on its own ephemeral port.
            ConnectionRepository.start(context, serviceOwner = batteryOwner, listenPort = 0)
            withContext(Dispatchers.Main) {
                batteryObserver = BatteryObserver(context, batteryScope, batteryOwner).also { it.start() }
            }
            val invitationFile = File(context.filesDir, "test-pairing-invitation")
            var qrDecodeVerified = false
            val connection = if (invitationFile.isFile) {
                val fixture = try { wireJson.parseToJsonElement(invitationFile.readText()).jsonObject } finally { invitationFile.delete() }
                val modules = fixture.getValue("modules").jsonArray.map { it.jsonPrimitive.content }
                val width = modules.size
                assertTrue("Rust QR matrix must be bounded and square", width in 21..129 && modules.all { it.length == width && it.all { bit -> bit == '0' || bit == '1' } })
                val side = (width + 8) * 3
                val luminance = ByteArray(side * side) { index ->
                    val x = index % side / 3 - 4
                    val y = index / side / 3 - 4
                    if (x in 0 until width && y in 0 until width && modules[y][x] == '1') 0 else 255.toByte()
                }
                val decoded = PairingQrDecoder().decode(luminance, side, side)
                assertTrue("The offline phone decoder must recover the Rust-generated invitation", decoded != null && decoded == fixture.getValue("payload").jsonPrimitive.content)
                qrDecodeVerified = true
                ConnectionRepository.connectInvitation(decoded!!)
                val state = ConnectionRepository.state.value
                // The screen shows its own wording for a scan; the address stays empty.
                assertTrue("Scanning must not retain the invitation in the address field", state.outgoingConnection?.address?.isEmpty() == true)
                assertTrue("Scanning must use the receipt-owned repository flow", state.outgoingConnection?.fromScan == true)
                assertNotNull("A valid invitation must return an acknowledged receipt", state.outgoingConnection?.receipt)
                state.outgoingConnection!!.receipt!!
            } else wireJson.decodeFromJsonElement<ConnectReceipt>(rpc("connect", "address" to address!!))
            assertFalse("Fresh fixture must require pairing", connection.paired)
            assertFalse("A validated connection must identify its session", connection.sessionId.isBlank())
            assertNotNull("Fresh connection must identify its own pairing request", connection.pairingRequestId)
            val request = waitFor(90_000) { snapshot().pairingRequests.firstOrNull {
                it.id == connection.pairingRequestId && it.peerId == connection.peerId
            } }
            assertEquals("The receipt must identify this exact live pairing session", connection.sessionId, request.id)
            // Scanning a code is this phone's consent (one "Add …?" question); a typed
            // address still asks. Either way nothing pairs until the desktop approves.
            assertEquals("Only a scan counts as this phone's consent", qrDecodeVerified, request.approvedLocally)
            assertTrue("This phone's consent alone never pairs", snapshot().peers.none { it.id == request.peerId && it.paired })
            Log.i("ONECONNECT_TEST", "ONECONNECT_PAIRING ${buildJsonObject { put("code", request.verificationCode); put("peerId", request.peerId) }}")
            waitFor(180_000) { if (approval.exists() && approval.readText().trim() == request.verificationCode) true else null }
            // A scan already consented; the desktop's approval completes the pairing.
            if (!request.approvedLocally) rpc("approvePairing", "requestId" to request.id)
            val peer = waitFor(60_000) { snapshot().peers.firstOrNull { it.id == request.peerId && it.paired && it.online } }
            Log.i("ONECONNECT_TEST", "ONECONNECT_PAIRED ${peer.id}")
            val before = snapshot()
            if (bidirectional) {
                val collision = File(before.receiveDirectory, "desktop-roundtrip.bin")
                // Never overwrite a pre-existing file, even if someone runs the fixture manually.
                val stream = java.nio.file.Files.newOutputStream(collision.toPath(), java.nio.file.StandardOpenOption.CREATE_NEW, java.nio.file.StandardOpenOption.WRITE)
                sentinel = collision
                stream.use { it.write(sentinelBytes) }
            }
            Log.i("ONECONNECT_TEST", "ONECONNECT_READY")
            // Use the actual system battery provider, not a synthetic percentage.
            // The controller first verifies no reading was disclosed, then
            // verifies the explicitly granted reading and its withdrawal.
            val batteryDefaultOff = !peer.permissions.shareBattery
            assertTrue("Fresh pairing must not enable battery sharing", batteryDefaultOff)
            var batteryConsentVerified = false
            if (bidirectional) {
                waitForRepository(30_000) { ConnectionRepository.state.value.snapshot.localBattery }
                waitFor(60_000) { if (batteryGrant.isFile && batteryGrant.readText().trim() == "allow") true else null }
                ConnectionRepository.command("setPermission", "peerId" to peer.id, "permission" to "battery", "value" to "allow")
                val sharedBattery = waitForRepository(30_000) {
                    val state = ConnectionRepository.state.value.snapshot
                    state.localBattery.takeIf { state.peers.any { it.id == peer.id && it.permissions.shareBattery } }
                }
                Log.i("ONECONNECT_TEST", "ONECONNECT_BATTERY_SHARED ${wireJson.encodeToJsonElement(sharedBattery)}")
                waitFor(60_000) { if (batteryGrant.isFile && batteryGrant.readText().trim() == "block") true else null }
                ConnectionRepository.command("setPermission", "peerId" to peer.id, "permission" to "battery", "value" to "block")
                waitForRepository(30_000) {
                    ConnectionRepository.state.value.snapshot.peers.firstOrNull { it.id == peer.id && !it.permissions.shareBattery }
                }
                batteryConsentVerified = true
            }
            val data = ByteArray(256 * 1024) { (it % 251).toByte() }
            val selected = listOf("android-roundtrip.bin", "android-second.bin").map { name ->
                val source = File(before.receiveDirectory, name)
                val stream = java.nio.file.Files.newOutputStream(source.toPath(), java.nio.file.StandardOpenOption.CREATE_NEW, java.nio.file.StandardOpenOption.WRITE)
                outgoingSources += source
                stream.use { it.write(data) }
                FileProvider.getUriForFile(context, "${context.packageName}.files", source)
            }
            rpc("sendText", "peerId" to peer.id, "text" to "OneConnect Android integration")
            ConnectionRepository.refresh()
            ConnectionRepository.enqueueFiles(context, peer.id, selected)
            val queue = waitForRepository(120_000) {
                ConnectionRepository.state.value.sendQueue.takeIf { it.files.size == selected.size && !it.active }
            }
            // The fixture starts with an empty app data directory. A completed
            // picker batch must leave neither resumable entries nor staged files.
            waitForRepository(10_000) {
                val staged = OutgoingTrees.durableRoot(context)
                true.takeIf { rpc("pendingSendSources").jsonObject.isEmpty() &&
                    staged.isDirectory && staged.listFiles()?.isEmpty() == true }
            }
            val sentFiles = queue.files.map { file ->
                assertEquals("Generated queued file failed: ${file.error ?: "no error supplied"}", "complete", file.status)
                snapshot().transfers.first { it.id == file.transferId }.also { sent ->
                    Log.i("ONECONNECT_TEST", "ONECONNECT_GENERATED_TRANSFER ${buildJsonObject { put("direction", "send"); put("status", sent.status); put("error", sent.error); put("totalBytes", sent.totalBytes); put("transferredBytes", sent.transferredBytes) }}")
                    assertEquals("Generated outgoing file failed: ${sent.error ?: "no error supplied"}", "complete", sent.status)
                    assertEquals(data.size.toLong(), sent.totalBytes)
                }
            }
            assertEquals(listOf("android-roundtrip.bin", "android-second.bin"), sentFiles.map { it.fileName })
            val sent = sentFiles.first()
            var received: Transfer? = null
            var message: ReceivedMessage? = null
            var collisionPreserved = false
            if (bidirectional) {
                received = waitFor(120_000) { snapshot().transfers.firstOrNull { it.direction == "receive" && it.status == "complete" && it.id !in before.transfers.map(Transfer::id) } }
                // Activity keeps sent messages too; this is the one from the desktop.
                message = waitFor(60_000) { snapshot().messages.firstOrNull { it.direction == "receive" && it.id !in before.messages.map(ReceivedMessage::id) } }
                assertEquals("OneConnect desktop integration", message.text)
                assertArrayEquals("The generated sentinel must not be replaced", sentinelBytes, sentinel!!.readBytes())
                assertNotEquals("A colliding incoming file needs its own name", sentinel!!.name, received.fileName)
                collisionPreserved = true
            }
            val final = snapshot()
            val result = buildJsonObject {
                put("paired", peer.paired)
                put("peerId", peer.id)
                put("connectionReceiptVerified", true)
                put("qrDecodeVerified", qrDecodeVerified)
                put("invitationClaimVerified", qrDecodeVerified && ConnectionRepository.state.value.outgoingConnection?.receipt == connection)
                put("batteryDefaultOff", batteryDefaultOff)
                put("batteryConsentVerified", batteryConsentVerified)
                put("outboundStatus", sent.status)
                put("outboundBytes", sent.totalBytes)
                put("outboundSha256", sha256(data))
                put("outboundFiles", buildJsonArray {
                    sentFiles.forEach { file -> add(buildJsonObject {
                        put("fileName", file.fileName)
                        put("status", file.status)
                        put("totalBytes", file.totalBytes)
                        put("transferredBytes", file.transferredBytes)
                        put("sha256", sha256(data))
                    }) }
                })
                put("inboundTextReceived", message != null)
                put("inboundTextCorrect", message?.text == "OneConnect desktop integration")
                put("inboundCollisionPreserved", collisionPreserved)
                put("inboundFileReceived", received != null)
                received?.let {
                    val file = File(final.receiveDirectory, it.fileName)
                    assertTrue("Received file must exist", file.isFile)
                    put("inboundBytes", file.length())
                    val inboundSha256 = file.inputStream().use { input ->
                        val digest = MessageDigest.getInstance("SHA-256")
                        val buffer = ByteArray(64 * 1024)
                        while (true) { val count = input.read(buffer); if (count < 0) break; digest.update(buffer, 0, count) }
                        digest.digest().joinToString("") { byte -> "%02x".format(byte) }
                    }
                    assertEquals("The new collision-safe file must contain the generated fixture", sha256(data), inboundSha256)
                    put("inboundSha256", inboundSha256)
                }
            }
            output.writeText(result.toString())
            Log.i("ONECONNECT_TEST", "ONECONNECT_RESULT $result")
            if (bidirectional) {
                // A local receive can finish before its confirmation reaches the desktop.
                // Keep the engine alive until the controller verifies both directions.
                // Five minutes leaves room for the optional folder and resume checks.
                waitFor(300_000) {
                    if (controllerComplete.isFile && controllerComplete.readText().trim() == "complete") true else null
                }
            }
        } finally {
            approval.delete()
            controllerComplete.delete()
            batteryGrant.delete()
            withContext(kotlinx.coroutines.NonCancellable + Dispatchers.Main) { batteryObserver?.close() }
            batteryScope.cancel()
            sentinel?.delete()
            assertTrue("The fixture engine must confirm stopping", ConnectionRepository.stop(batteryOwner))
            outgoingSources.forEach { it.delete() }
        }
    }

    private fun rpc(action: String, vararg fields: Pair<String, String>): JsonElement {
        val request = buildJsonObject { put("action", action); fields.forEach { (key, value) -> put(key, value) } }
        val response = wireJson.parseToJsonElement(NativeBridge.transact(request.toString())).jsonObject
        assertFalse(response["error"]?.jsonPrimitive?.content.orEmpty(), response.containsKey("error"))
        return response["result"] ?: JsonNull
    }
    private fun snapshot(): Snapshot = wireJson.decodeFromJsonElement(rpc("snapshot"))
    private fun <T> waitFor(timeout: Long, condition: () -> T?): T {
        val deadline = android.os.SystemClock.elapsedRealtime() + timeout
        while (android.os.SystemClock.elapsedRealtime() < deadline) {
            condition()?.let { return it }
            Thread.sleep(250)
        }
        error("Timed out waiting for the real peer")
    }
    private suspend fun <T> waitForRepository(timeout: Long, condition: () -> T?): T {
        val deadline = android.os.SystemClock.elapsedRealtime() + timeout
        while (android.os.SystemClock.elapsedRealtime() < deadline) {
            coroutineContext.ensureActive()
            ConnectionRepository.refresh()
            condition()?.let { return it }
            delay(250)
        }
        error("Timed out waiting for the real SAF file queue")
    }
    private fun sha256(bytes: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
}
