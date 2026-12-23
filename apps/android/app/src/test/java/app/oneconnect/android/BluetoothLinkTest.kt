package app.oneconnect.android

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class BluetoothLinkTest {
    @Test fun theBridgeTokenIsSentAsTheBytesTheEngineGenerated() {
        assertArrayEquals(byteArrayOf(0x00, 0x7f, 0x80.toByte(), 0xff.toByte()), BluetoothLink.hex("007f80ff"))
    }

    @Test fun onlyTheSelectedBluetoothDialOpensItsPairingCode() {
        val other = PairingRequest("unrelated", "phone", "Desk", "11111 11111")
        val match = other.copy(id = "right", bluetoothAttempt = "dial")
        val earlier = other.copy(id = "old", bluetoothAttempt = "previous")
        assertEquals(null, BluetoothLink.matchRequest(listOf(other, earlier), "dial"))
        assertEquals(match, BluetoothLink.matchRequest(listOf(other, earlier, match), "dial"))
    }

    @Test fun theServiceUuidMatchesTheEngines() {
        // PCs dial this UUID; it must stay identical to crates/core/src/bluetooth.rs.
        val engine = File("../../../crates/core/src/bluetooth.rs").readText()
        assertEquals(true, engine.contains("\"${BluetoothLink.SERVICE_UUID}\""))
    }
}
