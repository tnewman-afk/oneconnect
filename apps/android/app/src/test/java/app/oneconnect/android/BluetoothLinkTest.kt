package app.oneconnect.android

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class BluetoothLinkTest {
    @Test fun theBridgeTokenIsSentAsTheBytesTheEngineGenerated() {
        assertArrayEquals(byteArrayOf(0x00, 0x7f, 0x80.toByte(), 0xff.toByte()), BluetoothLink.hex("007f80ff"))
    }

    @Test fun theServiceUuidMatchesTheEngines() {
        // PCs dial this UUID; it must stay identical to crates/core/src/bluetooth.rs.
        val engine = File("../../../crates/core/src/bluetooth.rs").readText()
        assertEquals(true, engine.contains("\"${BluetoothLink.SERVICE_UUID}\""))
    }
}
