package app.oneconnect.android

import android.Manifest
import android.app.ActivityManager
import android.app.AppOpsManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import androidx.annotation.StringRes
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.ui.graphics.vector.ImageVector
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Phone makers whose own battery managers stop apps that Android itself would leave alone. */
internal enum class Maker { XIAOMI, OPPO, VIVO, HUAWEI, ASUS, SAMSUNG, OTHER;
    companion object {
        fun of(manufacturer: String, brand: String): Maker {
            val names = listOf(manufacturer.lowercase(), brand.lowercase())
            fun any(vararg makers: String) = names.any { it in makers }
            return when {
                any("xiaomi", "redmi", "poco") -> XIAOMI
                any("oppo", "realme", "oneplus") -> OPPO
                any("vivo", "iqoo") -> VIVO
                any("huawei", "honor") -> HUAWEI
                any("asus") -> ASUS
                any("samsung") -> SAMSUNG
                else -> OTHER
            }
        }
        val current: Maker by lazy { of(Build.MANUFACTURER.orEmpty(), Build.BRAND.orEmpty()) }
    }
}

/**
 * Everything OneConnect can use on this phone, in the order it matters. The
 * first four keep it connected; the rest each switch on a feature.
 */
internal enum class SetupItem(@param:StringRes val title: Int, @param:StringRes val help: Int, val icon: ImageVector, val essential: Boolean = false) {
    NOTIFICATIONS(R.string.phone_setup_notifications, R.string.phone_setup_notifications_help, Icons.Outlined.NotificationsNone, essential = true),
    NEARBY(R.string.phone_setup_nearby, R.string.phone_setup_nearby_help, Icons.Outlined.Sensors, essential = true),
    BATTERY(R.string.phone_setup_battery, R.string.phone_setup_battery_help, Icons.Outlined.BatteryChargingFull, essential = true),
    AUTOSTART(R.string.phone_setup_autostart, R.string.phone_setup_autostart_help, Icons.Outlined.RestartAlt, essential = true),
    LISTENER(R.string.phone_setup_listener, R.string.phone_setup_listener_help, Icons.Outlined.MarkChatUnread),
    PHOTOS(R.string.phone_setup_photos, R.string.phone_setup_photos_help, Icons.Outlined.PhotoLibrary),
    CONTACTS(R.string.phone_setup_contacts, R.string.phone_setup_contacts_help, Icons.Outlined.Contacts),
    CAMERA(R.string.phone_setup_camera, R.string.phone_setup_camera_help, Icons.Outlined.QrCodeScanner),
    KEYBOARD(R.string.phone_setup_keyboard, R.string.phone_setup_keyboard_help, Icons.Outlined.Keyboard),
    REMOTE(R.string.phone_setup_remote, R.string.phone_setup_remote_help, Icons.Outlined.TouchApp),
}

/** [CHECK]: this phone won't tell apps, so the person confirms it. */
internal enum class SetupState { DONE, NEEDED, CHECK }

internal object PhoneSetup {
    private const val CHOSEN = "phone_setup_items"
    private const val WELCOMED = "phone_setup_welcomed"
    private const val CONFIRMED = "phone_setup_confirmed"
    private const val XIAOMI_AUTOSTART = 10008
    private fun prefs(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)

    fun welcomed(context: Context) = prefs(context).getBoolean(WELCOMED, false)
    fun setWelcomed(context: Context) = prefs(context).edit().putBoolean(WELCOMED, true).apply()

    fun permissions(item: SetupItem, sdk: Int = Build.VERSION.SDK_INT): List<String> = when (item) {
        SetupItem.NOTIFICATIONS -> if (sdk >= 33) listOf(Manifest.permission.POST_NOTIFICATIONS) else emptyList()
        SetupItem.NEARBY -> listOfNotNull(Manifest.permission.BLUETOOTH_CONNECT.takeIf { sdk >= 31 }, LocalNetworkAccess.PERMISSION.takeIf { sdk >= 37 })
        SetupItem.PHOTOS -> listOf(if (sdk >= 33) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE)
        SetupItem.CONTACTS -> listOf(Manifest.permission.READ_CONTACTS)
        SetupItem.CAMERA -> listOf(Manifest.permission.CAMERA)
        else -> emptyList()
    }

    /** The helper's jobs for an item; see PhoneHelper.setUp. */
    fun jobs(item: SetupItem, maker: Maker = Maker.current, sdk: Int = Build.VERSION.SDK_INT): List<String> = when (item) {
        SetupItem.BATTERY -> listOfNotNull(PhoneHelper.JOB_BATTERY, PhoneHelper.JOB_POWER_POLICY.takeIf { maker == Maker.XIAOMI })
        SetupItem.AUTOSTART -> listOfNotNull(PhoneHelper.JOB_AUTOSTART.takeIf { maker == Maker.XIAOMI })
        SetupItem.LISTENER -> listOf(PhoneHelper.JOB_LISTENER)
        SetupItem.KEYBOARD -> listOf(PhoneHelper.JOB_KEYBOARD)
        SetupItem.REMOTE -> listOf(PhoneHelper.JOB_REMOTE)
        else -> permissions(item, sdk)
    }

    /** What this phone has: older Android needs fewer permissions, and only some makers have Autostart. */
    fun items(maker: Maker = Maker.current, sdk: Int = Build.VERSION.SDK_INT): List<SetupItem> = SetupItem.entries.filter { item ->
        when (item) {
            SetupItem.NOTIFICATIONS, SetupItem.NEARBY -> permissions(item, sdk).isNotEmpty()
            SetupItem.AUTOSTART -> maker in listOf(Maker.XIAOMI, Maker.OPPO, Maker.VIVO, Maker.HUAWEI, Maker.ASUS)
            else -> true
        }
    }

    fun state(context: Context, item: SetupItem): SetupState {
        fun done(value: Boolean) = if (value) SetupState.DONE else SetupState.NEEDED
        return when (item) {
            SetupItem.BATTERY -> done(context.getSystemService(PowerManager::class.java)?.isIgnoringBatteryOptimizations(context.packageName) == true &&
                context.getSystemService(ActivityManager::class.java)?.isBackgroundRestricted != true)
            SetupItem.AUTOSTART -> autostart(context)
            SetupItem.LISTENER -> done(PhoneListener.hasAccess(context))
            SetupItem.KEYBOARD -> done(keyboardOn(context))
            SetupItem.REMOTE -> done(RemoteControl.enabled(context))
            else -> done(permissions(item).all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED })
        }
    }
    fun states(context: Context): Map<SetupItem, SetupState> = items().associateWith { state(context, it) }

    fun keyboardOn(context: Context) = context.getSystemService(InputMethodManager::class.java)?.enabledInputMethodList?.any { it.packageName == context.packageName } == true

    /** Xiaomi keeps Autostart as an app op it lets apps read about themselves; other makers say nothing. */
    private fun autostart(context: Context): SetupState {
        val mode = if (Maker.current != Maker.XIAOMI) null else runCatching {
            AppOpsManager::class.java.getMethod("checkOpNoThrow", Int::class.java, Int::class.java, String::class.java)
                .invoke(context.getSystemService(AppOpsManager::class.java), XIAOMI_AUTOSTART, android.os.Process.myUid(), context.packageName) as? Int
        }.getOrNull()
        return when {
            mode == AppOpsManager.MODE_ALLOWED -> SetupState.DONE
            mode != null -> SetupState.NEEDED
            prefs(context).getBoolean(CONFIRMED, false) -> SetupState.DONE
            else -> SetupState.CHECK
        }
    }
    /** The person says Autostart is on, where the phone won't. */
    fun confirmAutostart(context: Context) = prefs(context).edit().putBoolean(CONFIRMED, true).apply()

    /** Settings screens for an item, best first. Not every version of a maker's software has each one. */
    fun settings(context: Context, item: SetupItem, maker: Maker = Maker.current): List<Intent> {
        val details = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
        fun screen(pkg: String, name: String) = Intent().setComponent(ComponentName(pkg, name))
        val best = when (item) {
            SetupItem.NOTIFICATIONS -> listOf(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
            SetupItem.BATTERY -> listOfNotNull(
                screen("com.miui.powerkeeper", "com.miui.powerkeeper.ui.HiddenAppsConfigActivity")
                    .putExtra("package_name", context.packageName).putExtra("package_label", context.getString(R.string.app_name)).takeIf { maker == Maker.XIAOMI },
                Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
            SetupItem.AUTOSTART -> when (maker) {
                Maker.XIAOMI -> listOf(screen("com.miui.securitycenter", "com.miui.permcenter.autostart.AutoStartManagementActivity"))
                Maker.OPPO -> listOf(
                    screen("com.coloros.safecenter", "com.coloros.safecenter.startupapp.StartupAppListActivity"),
                    screen("com.coloros.safecenter", "com.coloros.safecenter.permission.startup.StartupAppListActivity"),
                    screen("com.oppo.safe", "com.oppo.safe.permission.startup.StartupAppListActivity"),
                    screen("com.oneplus.security", "com.oneplus.security.chainlaunch.view.ChainLaunchAppListActivity"))
                Maker.VIVO -> listOf(
                    screen("com.vivo.permissionmanager", "com.vivo.permissionmanager.activity.BgStartUpManagerActivity"),
                    screen("com.iqoo.secure", "com.iqoo.secure.ui.phoneoptimize.BgStartUpManager"))
                Maker.HUAWEI -> listOf(
                    screen("com.huawei.systemmanager", "com.huawei.systemmanager.startupmgr.ui.StartupNormalAppListActivity"),
                    screen("com.hihonor.systemmanager", "com.hihonor.systemmanager.startupmgr.ui.StartupNormalAppListActivity"),
                    screen("com.huawei.systemmanager", "com.huawei.systemmanager.optimize.process.ProtectActivity"))
                Maker.ASUS -> listOf(screen("com.asus.mobilemanager", "com.asus.mobilemanager.autostart.AutoStartActivity"))
                else -> emptyList()
            }
            SetupItem.LISTENER -> listOf(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
            SetupItem.KEYBOARD -> listOf(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
            SetupItem.REMOTE -> listOf(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
            else -> emptyList()
        }
        return best + details
    }

    /** Opens the first of an item's settings screens this phone has. */
    fun openSettings(context: Context, item: SetupItem) {
        settings(context, item).any { intent -> runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess }
    }

    /** Remote control hands a PC the whole screen, so it is never on without being chosen. */
    val recommended: Set<SetupItem> = SetupItem.entries.toSet() - SetupItem.REMOTE
    private fun chosen(context: Context): Set<SetupItem> = prefs(context).getStringSet(CHOSEN, null).orEmpty()
        .mapNotNull { name -> SetupItem.entries.find { it.name == name } }.toSet()

    /** Sets up [wanted] through the helper, one at a time; [onItem] hears each before and after. */
    suspend fun run(context: Context, wanted: Set<SetupItem>, onItem: suspend (SetupItem, SetupState?) -> Unit = { _, _ -> }) = withContext(Dispatchers.IO) {
        items().filter { it in wanted && state(context, it) != SetupState.DONE }.forEach { item ->
            onItem(item, null)
            jobs(item).forEach { job -> ShizukuLink.ask("") { it.setUp(job) } }
            onItem(item, state(context, item))
        }
        prefs(context).edit().putStringSet(CHOSEN, wanted.map { it.name }.toSet()).apply()
        applied(context)
    }

    /** An update, a restart or a phone maker's cleaner can undo part of the setup; put back only what was chosen. */
    suspend fun repair(context: Context) {
        val lost = chosen(context).filter { it in items() && state(context, it) == SetupState.NEEDED }.toSet()
        if (lost.isEmpty() || ShizukuLink.state.value != ShizukuLink.State.READY) return
        lost.forEach { item -> jobs(item).forEach { job -> ShizukuLink.ask("") { it.setUp(job) } } }
        applied(context)
    }

    private suspend fun applied(context: Context) = withContext(Dispatchers.Main) {
        if (BluetoothLink.allowed(context)) BluetoothLink.permissionGranted()
    }
}
