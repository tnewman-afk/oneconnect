package app.oneconnect.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.os.SystemClock
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Registered and closed by the service on the main thread, only while its native owner is running. */
internal class BatteryObserver(private val context: Context, private val scope: CoroutineScope, private val owner: String) {
    private data class Reading(val status: BatteryStatus?, val fresh: Boolean = false)
    private val readings = Channel<Reading>(Channel.CONFLATED)
    private val filter = IntentFilter(Intent.ACTION_BATTERY_CHANGED)
    private var registered = false
    private var worker: Job? = null
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == Intent.ACTION_BATTERY_CHANGED) {
                readings.trySend(Reading(runCatching { intent.readBattery() }.getOrNull()))
            }
        }
    }

    fun start() {
        check(worker == null) { "battery observer already started" }
        // ACTION_BATTERY_CHANGED is a protected system broadcast; no exported app receiver is needed.
        val initial = runCatching {
            context.registerReceiver(receiver, filter).also { registered = true }
        }.getOrNull()
        readings.trySend(Reading(initial.readBattery()))
        worker = scope.launch {
            var watched = false
            launch { ConnectionRepository.watched { it.shareBattery }.collect { watched = it; if (it) readings.trySend(Reading(readCurrentBattery(), fresh = true)) } }
            var previous: BatteryStatus? = null
            var sent = false
            var nextHeartbeat = SystemClock.elapsedRealtime()
            while (isActive) {
                val remaining = (nextHeartbeat - SystemClock.elapsedRealtime()).coerceAtLeast(1)
                val event = if (watched) withTimeoutOrNull(remaining) { readings.receive() } else readings.receive()
                val heartbeat = event == null || event.fresh
                val status = if (event == null) readCurrentBattery() else event.status
                if (heartbeat || !sent || status != previous) {
                    val accepted = try { ConnectionRepository.updateLocalBattery(status, owner) }
                    catch (cancelled: CancellationException) { throw cancelled }
                    if (accepted) { previous = status; sent = true }
                    // Native errors are retried at the next event/heartbeat; never keep a stale OS reading.
                    nextHeartbeat = SystemClock.elapsedRealtime() + HEARTBEAT_MS
                }
            }
        }
    }

    private fun readCurrentBattery(): BatteryStatus? = runCatching {
        context.registerReceiver(null, filter).readBattery()
    }.getOrNull()

    fun close() {
        if (registered) { runCatching { context.unregisterReceiver(receiver) }; registered = false }
        worker?.cancel()
        worker = null
        readings.close()
    }

    companion object { private const val HEARTBEAT_MS = 30_000L }
}

private fun Intent?.readBattery(): BatteryStatus? {
    if (this == null || action != Intent.ACTION_BATTERY_CHANGED) return null
    return batteryStatus(
        getIntExtra(BatteryManager.EXTRA_LEVEL, -1),
        getIntExtra(BatteryManager.EXTRA_SCALE, -1),
        getIntExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_UNKNOWN),
        getBooleanExtra(BatteryManager.EXTRA_PRESENT, false),
    )
}
