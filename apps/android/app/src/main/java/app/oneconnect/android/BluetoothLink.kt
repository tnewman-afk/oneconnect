package app.oneconnect.android

import android.Manifest
import android.bluetooth.BluetoothAdapter
import android.content.BroadcastReceiver
import android.content.Intent
import android.content.IntentFilter
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.withTimeoutOrNull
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
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.Socket
import java.util.UUID

/**
 * Bluetooth when there's no Wi‑Fi (plan §14, Phase 4, 4.11). While it is on
 * (the default) and Android allows Nearby devices, this phone listens on
 * RFCOMM under OneConnect's service UUID, and Add device › Over Bluetooth
 * dials a PC paired in Android's Bluetooth settings — so a phone and PC that
 * never shared a network can be added and used. Each connection is handed
 * to the engine through a one-time loopback port and token (bluetooth.rs),
 * so the same TLS, pairing codes and grants apply.
 */
internal class BluetoothLink(private val context: Context, private val scope: CoroutineScope) {
    private var job: Job? = null
    @Volatile private var server: BluetoothServerSocket? = null

    @SuppressLint("MissingPermission") // allowed() checks it first
    fun start() {
        running = this
        scope.launch { ConnectionRepository.setDualLinks(dualLinks(context)) }
        if (job != null || !enabled(context) || !allowed(context)) return
        val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return
        job = scope.launch(Dispatchers.IO) {
            while (isActive) {
                val socket = runCatching {
                    val listening = server ?: adapter.listenUsingRfcommWithServiceRecord(SERVICE_NAME, UUID.fromString(SERVICE_UUID)).also { server = it }
                    listening.accept()
                }.getOrNull()
                if (socket == null) { server?.let { runCatching { it.close() } }; server = null; awaitBluetooth(adapter); continue }
                launch { bridge(socket, dialed = false) }
            }
        }
    }

    /** Bluetooth is off: sleep until Android says it is on, rather than trying again and again. */
    private suspend fun awaitBluetooth(adapter: BluetoothAdapter) {
        val on = Channel<Unit>(Channel.CONFLATED)
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent?) {
                if (intent?.getIntExtra(BluetoothAdapter.EXTRA_STATE, 0) == BluetoothAdapter.STATE_ON) on.trySend(Unit)
            }
        }
        val registered = runCatching { context.registerReceiver(receiver, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED)) }.isSuccess
        try {
            // On already, so something else went wrong: one more try in a while.
            if (!registered || adapter.isEnabled) withTimeoutOrNull(RETRY_MS) { on.receive() } else on.receive()
        } finally { if (registered) runCatching { context.unregisterReceiver(receiver) } }
    }

    fun close() {
        if (running === this) running = null
        job?.cancel(); job = null
        server?.let { runCatching { it.close() } }
        server = null
    }

    /** A device paired in Android's Bluetooth settings. */
    data class Paired(val name: String, val address: String)

    companion object {
        /** The engine's BLUETOOTH_UUID; the same in every OneConnect build. */
        const val SERVICE_UUID = "4f6e6543-6f6e-6e65-6374-000000000b7e" // not interface text
        private const val SERVICE_NAME = "OneConnect" // not interface text: SDP record name
        private const val RETRY_MS = 60_000L
        private const val PREF = "bluetooth_link" // not interface text
        private const val DUAL = "bluetooth_dual_links" // not interface text
        private val pumps = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        /** The engine's bridge listens on IPv4 loopback; Android's default loopback is ::1. */
        private val LOOPBACK: InetAddress = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))

        /** The listener of the running connection service, so turning the option on starts it at once. */
        @Volatile private var listener: java.lang.ref.WeakReference<BluetoothLink>? = null
        private var running: BluetoothLink?
            get() = listener?.get()
            set(value) { listener = value?.let { java.lang.ref.WeakReference(it) } }

        fun hex(text: String): ByteArray = ByteArray(text.length / 2) { text.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        fun enabled(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getBoolean(PREF, true)
        fun setEnabled(context: Context, on: Boolean) {
            context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putBoolean(PREF, on).apply()
            running?.let { if (on) it.start() else { it.close(); running = it } }
        }
        /** Keep Bluetooth connected alongside Wi‑Fi (on by default). */
        fun dualLinks(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getBoolean(DUAL, true)
        fun setDualLinks(context: Context, on: Boolean) {
            context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putBoolean(DUAL, on).apply()
            ConnectionRepository.launch { ConnectionRepository.setDualLinks(on) }
        }
        val permission: String get() = if (Build.VERSION.SDK_INT >= 31) Manifest.permission.BLUETOOTH_CONNECT else Manifest.permission.BLUETOOTH
        fun allowed(context: Context) = context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

        /** Android just allowed Nearby devices: start listening if the option is on. */
        fun permissionGranted() { running?.start() }

        /** Devices paired in Android's Bluetooth settings, by name. */
        @SuppressLint("MissingPermission") // allowed() checks it first
        fun paired(context: Context): List<Paired> {
            if (!allowed(context)) return emptyList()
            val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return emptyList()
            return runCatching { adapter.bondedDevices.orEmpty().map { Paired(it.name ?: it.address, it.address) } }.getOrDefault(emptyList())
                .sortedBy { it.name.lowercase() }
        }

        fun matchRequest(requests: List<PairingRequest>, attempt: String) =
            requests.singleOrNull { it.bluetoothAttempt == attempt }

        /** Only a request for this local dial may open its code screen automatically. */
        @SuppressLint("MissingPermission") // allowed() checks it first
        suspend fun dial(context: Context, address: String): String? = withContext(Dispatchers.IO) {
            if (!allowed(context) || !enabled(context)) return@withContext null
            val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return@withContext null
            val socket = runCatching {
                runCatching { adapter.cancelDiscovery() }
                adapter.getRemoteDevice(address).createRfcommSocketToServiceRecord(UUID.fromString(SERVICE_UUID))
            }.getOrNull() ?: return@withContext null
            if (runCatching { socket.connect() }.isFailure || !enabled(context)) {
                runCatching { socket.close() }
                return@withContext null
            }
            val attempt = UUID.randomUUID().toString()
            pumps.launch { bridge(socket, dialed = true, attempt = attempt) }
            attempt
        }

        private suspend fun bridge(socket: BluetoothSocket, dialed: Boolean, attempt: String? = null) {
            val local = runCatching {
                val reply = ConnectionRepository.bluetoothBridge(dialed, attempt) ?: error("engine not running") // not interface text
                Socket(LOOPBACK, reply.first).apply { getOutputStream().write(hex(reply.second)); getOutputStream().flush() }
            }.getOrElse { error ->
                android.util.Log.w("OneConnect", "Bluetooth hand-off to the engine failed", error) // not interface text
                runCatching { socket.close() }; return
            }
            val done = { runCatching { socket.close() }; runCatching { local.close() }; Unit }
            pumps.launch { try { pump(socket.inputStream, local.getOutputStream()) } catch (_: java.io.IOException) { /* closed */ } finally { done() } }
            try { pump(local.getInputStream(), socket.outputStream) } catch (_: java.io.IOException) { /* closed */ } finally { done() }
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
    }
}
