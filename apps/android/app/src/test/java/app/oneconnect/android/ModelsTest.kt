package app.oneconnect.android

import kotlinx.serialization.json.decodeFromJsonElement
import org.junit.Assert.*
import org.junit.Test

class ModelsTest {
    @Test fun snapshotPreservesPairingCodeAndDeniesDefaultTrust() {
        val snapshot = wireJson.decodeFromJsonElement<Snapshot>(wireJson.parseToJsonElement("""{"localDevice":{"id":"phone","name":"Phone","platform":"android","port":45454},"peers":[{"id":"pc","name":"PC"}],"pairingRequests":[{"id":"request","peerId":"pc","peerName":"PC","verificationCode":"012345"}],"futureField":true}"""))
        assertEquals("012345", snapshot.pairingRequests.single().verificationCode)
        assertFalse(snapshot.peers.single().paired)
        assertFalse(snapshot.peers.single().online)
    }
    @Test fun fileDisplayNamesCannotEscapeStagingFolder() {
        assertEquals("photo.jpg", safeFileName("../../photo.jpg"))
        assertEquals("photo.jpg", safeFileName("C:\\private\\photo.jpg"))
        assertEquals("Shared file", safeFileName(".."))
        assertFalse(safeFileName("file\u0000name").contains('\u0000'))
        assertEquals("_CON.txt", safeFileName("CON.txt"))
        assertTrue(safeFileName("猫".repeat(180)).toByteArray().size <= 220)
    }
    @Test fun manualAddressesRequireUsablePort() {
        assertEquals("192.168.1.2:45454", requireManualAddress(" 192.168.1.2:45454 "))
        assertEquals("[fd00::1]:45454", requireManualAddress("[fd00::1]:45454"))
        listOf("", "192.168.1.2", "host:0", "host:65536", "https://host:443", "hostname:123", "999.1.1.1:123").forEach {
            assertTrue(runCatching { requireManualAddress(it) }.isFailure)
        }
    }
    @Test fun finishedTransferStatesStopTemporaryFileRetention() {
        assertTrue(Transfer("a", "b", "c", status = "complete").isFinished())
        assertTrue(Transfer("a", "b", "c", status = "cancelled").isFinished())
        assertFalse(Transfer("a", "b", "c", status = "hashing").isFinished())
    }
    @Test fun incomingPermissionsPreserveLegacyDefaultsAndDecodeExplicitBlocks() {
        val legacy = wireJson.decodeFromJsonElement<Peer>(wireJson.parseToJsonElement("""{"id":"legacy","name":"Laptop","paired":true}"""))
        assertTrue(legacy.permissions.receiveFiles)
        assertTrue(legacy.permissions.receiveText)
        assertFalse(legacy.permissions.shareBattery)
        assertNull(legacy.battery)
        val blocked = wireJson.decodeFromJsonElement<Peer>(wireJson.parseToJsonElement("""{"id":"current","name":"Laptop","paired":true,"permissions":{"receiveFiles":false,"receiveText":false}}"""))
        assertFalse(blocked.permissions.receiveFiles)
        assertFalse(blocked.permissions.receiveText)
    }
    @Test fun batterySnapshotDecodesExplicitOptInAndOptionalReadings() {
        val snapshot = wireJson.decodeFromJsonElement<Snapshot>(wireJson.parseToJsonElement("""{"localBattery":{"level":61,"charging":false},"peers":[{"id":"pc","name":"Laptop","paired":true,"online":true,"permissions":{"shareBattery":true},"battery":{"level":42,"charging":true,"updatedAt":12345}}]}"""))
        assertEquals(BatteryStatus(61, false), snapshot.localBattery)
        assertTrue(snapshot.peers.single().permissions.shareBattery)
        assertEquals(RemoteBattery(42, true, 12345), snapshot.peers.single().visibleBattery(nowSeconds = 12350))
        val empty = wireJson.decodeFromJsonElement<Snapshot>(wireJson.parseToJsonElement("""{}"""))
        assertNull(empty.localBattery)
    }
}
