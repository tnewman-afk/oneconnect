package app.oneconnect.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.wifi.WifiManager
import android.os.PowerManager

/**
 * Lets Wi-Fi pass multicast up while it can find something. Android filters
 * it otherwise, because every announcement on the network wakes the phone:
 * holding the lock all day is one of the costliest things an app can do. So
 * it is held only with the screen on and a device still to find. With the
 * screen off, PCs keep dialing this phone directly.
 */
internal class DiscoveryLock(private val context: Context, private val onScreenOn: () -> Unit) : AutoCloseable {
    private val lock = (context.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
        ?.createMulticastLock("oneconnect-discovery")?.apply { setReferenceCounted(false) }
    private var screenOn = context.getSystemService(PowerManager::class.java)?.isInteractive != false
    private var searching = true
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            screenOn = intent?.action == Intent.ACTION_SCREEN_ON
            apply()
            if (screenOn && searching) onScreenOn()
        }
    }

    init {
        context.registerReceiver(receiver, IntentFilter(Intent.ACTION_SCREEN_ON).apply { addAction(Intent.ACTION_SCREEN_OFF) })
        apply()
    }

    @Synchronized fun update(snapshot: Snapshot) {
        searching = searching(snapshot)
        apply()
    }

    @Synchronized private fun apply() {
        runCatching { if (screenOn && searching) { if (lock?.isHeld == false) lock.acquire() } else if (lock?.isHeld == true) lock.release() }
    }

    override fun close() {
        runCatching { context.unregisterReceiver(receiver) }
        runCatching { if (lock?.isHeld == true) lock.release() }
    }

    companion object {
        /** Someone still to find: no devices yet, or one of them is away. */
        fun searching(snapshot: Snapshot) = snapshot.peers.none { it.paired } || snapshot.peers.any { it.paired && !it.online }
    }
}
