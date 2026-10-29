package app.oneconnect.android

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothServerSocket
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.Socket
import java.util.UUID

/**
 * Bluetooth when there's no Wi‑Fi (plan §14, Phase 4, 4.11). While the person
 * has it on, this phone listens on RFCOMM under OneConnect's service UUID;
 * PCs dial their OS-paired phones by it when they can't reach one over IP.
 * Each connection is handed to the engine through a one-time loopback port
 * and token (bluetooth.rs), so the same TLS, identity and grants apply.
 */
internal class BluetoothLink(private val context: Context, private val scope: CoroutineScope) {
    private var job: Job? = null
    @Volatile private var server: BluetoothServerSocket? = null

    @SuppressLint("MissingPermission") // allowed() checks it first
    fun start() {
        if (job != null || !enabled(context) || !allowed(context)) return
        val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return
        job = scope.launch(Dispatchers.IO) {
            while (isActive) {
                val socket = runCatching {
                    val listening = server ?: adapter.listenUsingRfcommWithServiceRecord(SERVICE_NAME, UUID.fromString(SERVICE_UUID)).also { server = it }
                    listening.accept()
                }.getOrNull()
                if (socket == null) { server?.let { runCatching { it.close() } }; server = null; delay(10_000); continue }
                launch { bridge(socket) }
            }
        }
    }

    fun close() {
        job?.cancel(); job = null
        server?.let { runCatching { it.close() } }
        server = null
    }

    private suspend fun bridge(socket: BluetoothSocket) {
        val local = runCatching {
            val reply = ConnectionRepository.bluetoothBridge() ?: error("engine not running") // not interface text
            Socket(InetAddress.getLoopbackAddress(), reply.first).apply { getOutputStream().write(hex(reply.second)); getOutputStream().flush() }
        }.getOrElse { runCatching { socket.close() }; return }
        val done = { runCatching { socket.close() }; runCatching { local.close() }; Unit }
        scope.launch(Dispatchers.IO) { pump(socket.inputStream, local.getOutputStream()); done() }
        pump(local.getInputStream(), socket.outputStream)
        done()
    }

    private fun pump(from: InputStream, to: OutputStream) = runCatching {
        val buffer = ByteArray(16 * 1024)
        while (true) {
            val read = from.read(buffer)
            if (read < 0) break
            to.write(buffer, 0, read)
            to.flush()
        }
    }

    companion object {
        /** The engine's BLUETOOTH_UUID; the same in every OneConnect build. */
        const val SERVICE_UUID = "4f6e6543-6f6e-6e65-6374-000000000b7e" // not interface text
        private const val SERVICE_NAME = "OneConnect" // not interface text: SDP record name
        private const val PREF = "bluetooth_link" // not interface text

        fun hex(text: String): ByteArray = ByteArray(text.length / 2) { text.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        fun enabled(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getBoolean(PREF, false)
        fun setEnabled(context: Context, on: Boolean) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putBoolean(PREF, on).apply()
        val permission: String get() = if (Build.VERSION.SDK_INT >= 31) Manifest.permission.BLUETOOTH_CONNECT else Manifest.permission.BLUETOOTH
        fun allowed(context: Context) = context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }
}
