package app.oneconnect.android

import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.*
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.security.MessageDigest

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
        val bidirectional = args.getString("bidirectional") == "true"
        val sentinelBytes = "OneConnect generated collision fixture".toByteArray(Charsets.UTF_8)
        var sentinel: File? = null
        try {
            // adb reverse reserves the fixture's port; this phone listens on its own ephemeral port.
            ConnectionRepository.start(context, listenPort = 0)
            rpc("connect", "address" to address!!)
            val request = waitFor(90_000) { snapshot().pairingRequests.firstOrNull() }
            Log.i("ONECONNECT_TEST", "ONECONNECT_PAIRING ${buildJsonObject { put("code", request.verificationCode); put("peerId", request.peerId) }}")
            waitFor(180_000) { if (approval.exists() && approval.readText().trim() == request.verificationCode) true else null }
            rpc("approvePairing", "requestId" to request.id)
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
            val outgoing = File(context.cacheDir, "android-roundtrip.bin")
            val data = ByteArray(256 * 1024) { (it % 251).toByte() }
            outgoing.writeBytes(data)
            rpc("sendText", "peerId" to peer.id, "text" to "OneConnect Android integration")
            val transferId = rpc("sendFile", "peerId" to peer.id, "path" to outgoing.absolutePath).jsonPrimitive.content
            val sent = waitFor(90_000) {
                snapshot().transfers.firstOrNull { it.id == transferId && it.isFinished() }
            }
            Log.i("ONECONNECT_TEST", "ONECONNECT_GENERATED_TRANSFER ${buildJsonObject { put("direction", "send"); put("status", sent.status); put("error", sent.error); put("totalBytes", sent.totalBytes); put("transferredBytes", sent.transferredBytes) }}")
            assertEquals("Generated outgoing file failed: ${sent.error ?: "no error supplied"}", "complete", sent.status)
            var received: Transfer? = null
            var message: ReceivedMessage? = null
            var collisionPreserved = false
            if (bidirectional) {
                received = waitFor(120_000) { snapshot().transfers.firstOrNull { it.direction == "receive" && it.status == "complete" && it.id !in before.transfers.map(Transfer::id) } }
                message = waitFor(60_000) { snapshot().messages.firstOrNull { it.id !in before.messages.map(ReceivedMessage::id) } }
                assertEquals("OneConnect desktop integration", message.text)
                assertArrayEquals("The generated sentinel must not be replaced", sentinelBytes, sentinel!!.readBytes())
                assertNotEquals("A colliding incoming file needs its own name", sentinel!!.name, received.fileName)
                collisionPreserved = true
            }
            val final = snapshot()
            val result = buildJsonObject {
                put("paired", peer.paired)
                put("peerId", peer.id)
                put("outboundStatus", sent.status)
                put("outboundBytes", sent.totalBytes)
                put("outboundSha256", sha256(data))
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
            outgoing.delete()
        } finally {
            approval.delete()
            sentinel?.delete()
            ConnectionRepository.stop()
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
    private fun sha256(bytes: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
}
