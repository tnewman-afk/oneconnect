package app.oneconnect.android

import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.content.ContextCompat

/**
 * Connects again after a restart or an update, unless the person paused
 * connections, turned this off, or never added a device.
 */
class StartOnBoot : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action !in ACTIONS || !shouldStart(context)) return
        // Refused where Android restricts background starts; opening the app connects then.
        runCatching { ContextCompat.startForegroundService(context, Intent(context, ConnectionService::class.java)) }
    }

    companion object {
        private const val ENABLED = "start_on_boot"
        private const val PAUSED = "connections_paused"
        private const val HAS_DEVICES = "has_devices"
        private val ACTIONS = setOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)
        private fun prefs(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)

        fun enabled(context: Context) = prefs(context).getBoolean(ENABLED, true)
        fun setEnabled(context: Context, on: Boolean) { prefs(context).edit().putBoolean(ENABLED, on).apply(); listen(context) }
        fun paused(context: Context) = prefs(context).getBoolean(PAUSED, false)
        /** Written at once: turning off ends the process soon after. */
        fun setPaused(context: Context, paused: Boolean) {
            if (paused(context) == paused) return
            prefs(context).edit().putBoolean(PAUSED, paused).commit()
            listen(context)
        }
        /** Android doesn't even start OneConnect for a restart it would ignore. */
        private fun listen(context: Context) = runCatching {
            context.packageManager.setComponentEnabledSetting(ComponentName(context, StartOnBoot::class.java),
                if (enabled(context) && !paused(context)) PackageManager.COMPONENT_ENABLED_STATE_DEFAULT else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP)
        }
        fun setHasDevices(context: Context, any: Boolean) = prefs(context).edit().putBoolean(HAS_DEVICES, any).apply()

        /** Connections are meant to be on: there is a device and the person didn't pause. */
        fun wanted(context: Context) = prefs(context).getBoolean(HAS_DEVICES, false) &&
            !prefs(context).getBoolean(PAUSED, false) && LocalNetworkAccess.granted(context)
        fun shouldStart(context: Context) = enabled(context) && wanted(context)
    }
}
