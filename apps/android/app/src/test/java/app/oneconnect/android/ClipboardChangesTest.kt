package app.oneconnect.android

import org.junit.Assert.*
import org.junit.Test

class ClipboardChangesTest {
    private val peer = Peer("pc", "PC", paired = true, online = true, permissions = PeerPermissions(syncClipboard = true))
    @Test fun startsWithBaselineAndDoesNotEchoReceivedCopies() {
        val changes = ClipboardChanges()
        assertTrue(changes.changed("old clipboard", listOf(peer)).isEmpty())
        assertEquals(listOf("pc"), changes.changed("new copy", listOf(peer)))
        assertTrue(changes.changed("new copy", listOf(peer)).isEmpty())
        changes.received("remote copy")
        assertTrue(changes.changed("remote copy", listOf(peer)).isEmpty())
        assertEquals(listOf("pc"), changes.changed("next local copy", listOf(peer)))
    }
    @Test fun requiresOptInOnlineStateAndNewCopyAfterReconnecting() {
        val changes = ClipboardChanges()
        changes.changed("baseline", listOf(peer))
        assertTrue(changes.changed("offline copy", listOf(peer.copy(online = false))).isEmpty())
        assertTrue(changes.changed("offline copy", listOf(peer)).isEmpty())
        assertEquals(listOf("pc"), changes.changed("online copy", listOf(peer)))
        assertTrue(changes.changed("blocked copy", listOf(peer.copy(permissions = PeerPermissions()))).isEmpty())
        assertTrue(changes.changed("blocked copy", listOf(peer)).isEmpty())
        assertTrue(changes.changed("😊".repeat(8193), listOf(peer)).isEmpty())
        assertTrue(changes.changed(" ", listOf(peer)).isEmpty())
    }
}
