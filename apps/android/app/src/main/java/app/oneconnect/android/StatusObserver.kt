package app.oneconnect.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Environment
import android.os.StatFs
import android.telephony.TelephonyManager
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Reads signal, network, free storage and ringer mode for devices this phone
 * allows to see them. The engine sends a reading only when it changes and only
 * to those devices; a ringer change is sent at once, the rest within [POLL_MS].
 */
internal class StatusObserver(private val context: Context, private val scope: CoroutineScope, private val owner: String) {
    private val changed = Channel<Unit>(Channel.CONFLATED)
    private var registered = false
    private var worker: Job? = null
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) { changed.trySend(Unit) }
    }

    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: android.net.Network, capabilities: NetworkCapabilities) { changed.trySend(Unit) }
        override fun onLost(network: android.net.Network) { changed.trySend(Unit) }
    }

    fun start() {
        check(worker == null) { "status observer already started" } // not interface text
        // RINGER_MODE_CHANGED and the Do Not Disturb change are protected system broadcasts.
        val filter = IntentFilter(AudioManager.RINGER_MODE_CHANGED_ACTION).apply { addAction(android.app.NotificationManager.ACTION_INTERRUPTION_FILTER_CHANGED) }
        registered = runCatching { context.registerReceiver(receiver, filter) }.isSuccess
        runCatching { context.getSystemService(ConnectivityManager::class.java)?.registerDefaultNetworkCallback(network) }
        worker = scope.launch {
            var watched = false
            launch { ConnectionRepository.watched { it.shareStatus }.collect { watched = it; changed.trySend(Unit) } }
            var previous: PhoneStatus? = null
            while (isActive) {
                val status = read()
                if (status != previous) {
                    val sent = try { ConnectionRepository.updateLocalStatus(status, owner) }
                    catch (cancelled: CancellationException) { throw cancelled }
                    if (sent) previous = status
                }
                if (watched) withTimeoutOrNull(POLL_MS) { changed.receive() } else changed.receive()
            }
        }
    }

    fun close() {
        if (registered) { runCatching { context.unregisterReceiver(receiver) }; registered = false }
        runCatching { context.getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(network) }
        worker?.cancel()
        worker = null
        changed.close()
    }

    private fun read(): PhoneStatus {
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        val capabilities = runCatching { connectivity?.getNetworkCapabilities(connectivity.activeNetwork) }.getOrNull()
        val network = when {
            capabilities == null -> "none" // not interface text
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi" // not interface text
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular" // not interface text
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet" // not interface text
            else -> null
        }
        val telephony = context.getSystemService(TelephonyManager::class.java)
        // A Wi-Fi-only tablet has no signal to show.
        val signal = runCatching { telephony?.takeIf { it.phoneType != TelephonyManager.PHONE_TYPE_NONE }?.signalStrength?.level }.getOrNull()
        val storage = runCatching { StatFs(Environment.getDataDirectory().path) }.getOrNull()
        val ringer = when (context.getSystemService(AudioManager::class.java)?.ringerMode) {
            AudioManager.RINGER_MODE_NORMAL -> "normal" // not interface text
            AudioManager.RINGER_MODE_VIBRATE -> "vibrate" // not interface text
            AudioManager.RINGER_MODE_SILENT -> "silent" // not interface text
            else -> null
        }
        // Do Not Disturb, for PCs that follow it; reading it needs no permission.
        val dnd = context.getSystemService(android.app.NotificationManager::class.java)?.currentInterruptionFilter?.let(::isQuiet)
        return PhoneStatus(signal?.coerceIn(0, 4), network, storage?.availableBytes, storage?.totalBytes, ringer, dnd)
    }

    companion object {
        /** Signal and storage only; the ringer, Do Not Disturb and network changes are pushed. */
        private const val POLL_MS = 60_000L
        /** Any filter but "all" means Do Not Disturb is on; unknown means it can't tell. */
        fun isQuiet(filter: Int): Boolean? = when (filter) {
            android.app.NotificationManager.INTERRUPTION_FILTER_ALL -> false
            android.app.NotificationManager.INTERRUPTION_FILTER_UNKNOWN -> null
            else -> true
        }
    }
}
