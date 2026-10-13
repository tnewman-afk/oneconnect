package app.oneconnect.android

import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.nio.file.Files

class StopReplyTest {
    @Test fun onlyAnExplicitNullSuccessCanCommitStopping() {
        val invalid = listOf("not JSON", "[]", "{}", "{\"error\":\"Failed to stop\"}", "{\"result\":null,\"error\":null}",
            "{\"result\":{}}", "{\"result\":\"null\"}")
        invalid.forEach { reply ->
            var committed = false
            assertTrue("A failed or malformed reply must be rejected", runCatching { commitConfirmedStop(reply) { committed = true } }.isFailure)
            assertFalse("No lifecycle state may change without an acknowledgement", committed)
        }
        var committed = false
        commitConfirmedStop("{\"result\":null}") { committed = true }
        assertTrue(committed)
    }

    @Test fun anUnconfirmedStopKeepsNativeOwnershipAndItsSource() {
        val root = Files.createTempDirectory("oneconnect-stop-reply").toFile()
        try {
            val source = File(File(root, "owned").apply { mkdirs() }, "file.bin").apply { writeBytes(byteArrayOf(1, 2, 3)) }
            val staged = OutgoingFileStore().apply { accept("native-job", source) }
            var owner: String? = "service-owner"
            var running = true
            val commit = { owner = null; running = false; staged.engineStopped() }
            assertTrue(runCatching { commitConfirmedStop("{\"error\":\"Stop was not confirmed\"}", commit) }.isFailure)
            assertEquals("service-owner", owner)
            assertTrue(running)
            assertTrue("The native job must still be able to reopen its source", source.isFile)
            commitConfirmedStop("{\"result\":null}", commit)
            assertNull(owner)
            assertFalse(running)
            assertFalse(source.exists())
        } finally { root.deleteRecursively() }
    }
}
