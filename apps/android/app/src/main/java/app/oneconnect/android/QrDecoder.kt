package app.oneconnect.android

import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.nio.ByteBuffer

internal const val PAIRING_CODE_PREFIX = "oneconnect://pair/v1#"
internal const val MAX_PAIRING_CODE_BYTES = 2048
internal const val MAX_QR_FRAME_PIXELS = 1280 * 720

internal fun requirePairingCode(value: String): String {
    require(value.length <= MAX_PAIRING_CODE_BYTES && value.startsWith(PAIRING_CODE_PREFIX) &&
        value.all { it.code in 33..126 }) { "This is not a OneConnect pairing code. Ask for a new code on your other device." }
    return value
}

/** Copies only bounded luminance; handles padded rows and interleaved pixels. */
internal fun copyQrLuminance(buffer: ByteBuffer, width: Int, height: Int, rowStride: Int, pixelStride: Int): ByteArray? {
    if (width !in 1..1280 || height !in 1..1280 || width.toLong() * height > MAX_QR_FRAME_PIXELS || pixelStride !in 1..4) return null
    val rowBytes = (width.toLong() - 1) * pixelStride + 1
    val needed = (height.toLong() - 1) * rowStride + rowBytes
    if (rowStride < rowBytes || needed > buffer.remaining() || needed <= 0) return null
    val source = buffer.duplicate()
    val start = source.position()
    return ByteArray(width * height).also { result ->
        for (y in 0 until height) {
            if (pixelStride == 1) { source.position(start + y * rowStride); source.get(result, y * width, width) }
            else for (x in 0 until width) result[y * width + x] = source.get(start + y * rowStride + x * pixelStride)
        }
    }
}

/** One instance belongs to one analysis worker. No network decoder or image cache. */
internal class PairingQrDecoder {
    private val reader = QRCodeReader()
    fun decode(bytes: ByteArray, width: Int, height: Int): String? {
        if (width !in 1..1280 || height !in 1..1280 || width.toLong() * height > MAX_QR_FRAME_PIXELS || bytes.size < width * height) return null
        return try {
            val source = PlanarYUVLuminanceSource(bytes, width, height, 0, 0, width, height, false)
            reader.decode(BinaryBitmap(HybridBinarizer(source))).text.takeIf { it.length <= MAX_PAIRING_CODE_BYTES }
        } catch (_: ReaderException) { null } finally { reader.reset() }
    }
}

/** A frame decoded before pause cannot be delivered after pause/resume or close. */
internal class CameraScanGate {
    private var generation = 0L
    private var active = false
    private var accepted = false
    @Synchronized fun resume() { generation++; active = true }
    @Synchronized fun pause() { generation++; active = false }
    @Synchronized fun close() { generation++; active = false; accepted = true }
    @Synchronized fun frame(): Long? = generation.takeIf { active && !accepted }
    @Synchronized fun isCurrent(frame: Long): Boolean = active && !accepted && frame == generation
    @Synchronized fun accept(frame: Long): Boolean {
        if (!isCurrent(frame)) return false
        accepted = true
        return true
    }
}
