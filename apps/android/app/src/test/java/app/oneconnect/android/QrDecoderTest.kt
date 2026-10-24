package app.oneconnect.android

import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.*
import org.junit.Test
import java.nio.ByteBuffer

class QrDecoderTest {
    private fun image(text: String): Pair<ByteArray, Int> {
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 480, 480)
        return ByteArray(matrix.width * matrix.height) { index -> if (matrix[index % matrix.width, index / matrix.width]) 0 else 255.toByte() } to matrix.width
    }

    @Test fun offlineDecoderRecoversACodeWithoutInterpretingOtherLinks() {
        val payload = PAIRING_CODE_PREFIX + "a".repeat(800)
        val (bytes, width) = image(payload)
        val decoded = PairingQrDecoder().decode(bytes, width, width)
        assertTrue("Generated pairing code must survive QR encoding", decoded == payload)
        assertTrue(requirePairingCode(decoded!!) == payload)
        val (foreign, foreignWidth) = image("https://example.com")
        val link = PairingQrDecoder().decode(foreign, foreignWidth, foreignWidth)
        assertNotNull(link)
        assertTrue(runCatching { requirePairingCode(link!!) }.isFailure)
        assertTrue(runCatching { requirePairingCode(PAIRING_CODE_PREFIX + "a".repeat(MAX_PAIRING_CODE_BYTES)) }.isFailure)
        assertTrue(runCatching { requirePairingCode(PAIRING_CODE_PREFIX + "\n") }.isFailure)
    }

    @Test fun malformedOrOversizedFramesCannotAllocateAnUnboundedImage() {
        val decoder = PairingQrDecoder()
        assertNull(decoder.decode(ByteArray(1), 640, 480))
        assertNull(decoder.decode(ByteArray(100), Int.MAX_VALUE, Int.MAX_VALUE))
        assertNull(decoder.decode(ByteArray(64 * 64) { 255.toByte() }, 64, 64))
        assertNull(copyQrLuminance(ByteBuffer.allocate(10), 1280, 1280, 1280, 1))
        assertNull(copyQrLuminance(ByteBuffer.allocate(10), 2, 2, Int.MAX_VALUE, 1))
        assertNull(copyQrLuminance(ByteBuffer.allocate(10), 2, 2, 1, 1))
    }

    @Test fun paddedAndInterleavedRowsRespectBufferPositionAndBounds() {
        val source = ByteBuffer.wrap(byteArrayOf(99, 1, 0, 2, 0, 3, 0, 4, 88)).apply { position(1); limit(8) }
        assertArrayEquals(byteArrayOf(1, 2, 3, 4), copyQrLuminance(source, 2, 2, 4, 2))
        assertEquals(1, source.position())
        source.limit(7)
        assertNull(copyQrLuminance(source, 2, 2, 4, 2))
        assertArrayEquals(byteArrayOf(1, 2, 3, 4), copyQrLuminance(ByteBuffer.wrap(byteArrayOf(1, 2, 0, 3, 4)), 2, 2, 3, 1))
    }

    @Test fun pausedOrClosedCameraFramesCannotDeliverAndOnlyOneFrameWins() {
        val gate = CameraScanGate()
        assertNull(gate.frame())
        gate.resume()
        val stale = gate.frame()!!
        gate.pause()
        assertFalse(gate.accept(stale))
        gate.resume()
        val fresh = gate.frame()!!
        assertFalse(gate.accept(stale))
        assertTrue(gate.accept(fresh))
        assertFalse(gate.accept(fresh))
        gate.pause(); gate.resume()
        assertNull(gate.frame())
        val closed = CameraScanGate().apply { resume() }
        val closingFrame = closed.frame()!!
        closed.close(); closed.resume()
        assertFalse(closed.accept(closingFrame))
        assertNull(closed.frame())
    }
}
