package app.oneconnect.android

import android.app.ActivityManager
import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Process
import android.service.quicksettings.TileService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Off means off: no engine, no service, no notification listener, no helper
 * and, a moment later, no process. Nothing starts OneConnect again until the
 * person does, not even a restart of the phone.
 */
internal object PowerOff {
    private const val REMOTE_LENT = "remote_control_off" // not interface text
    private const val TILE = "tile_added" // not interface text
    private val EXIT_CHECKS_MS = longArrayOf(2_000, 3_000, 5_000, 10_000, 30_000)
    private val scope = CoroutineScope(Dispatchers.Default)
    private var leaving: Job? = null
    /** Android holds the tile for half a minute after a tap; ending before it lets go would start OneConnect again. */
    @Volatile var tileHeld = false
    private fun prefs(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)

    /** Connections have stopped: let go of everything that would keep this process, or start it again. */
    suspend fun finish(context: Context) {
        KeyboardLoan.giveBack(context)
        withContext(Dispatchers.Main) {
            PhoneListener.instance?.release()
            // Android keeps an app with an accessibility service running. The helper can turn it back on later; without it, leave it be.
            RemoteControl.instance?.takeIf { ShizukuLink.state.value == ShizukuLink.State.READY }?.let {
                prefs(context).edit().putBoolean(REMOTE_LENT, true).commit()
                it.disableSelf()
            }
            if (!tileHeld) refreshTile(context)
        }
        ShizukuLink.end()
        leaveWhenUnused(context)
    }

    /** On again: hand back what [finish] took. */
    suspend fun restore(context: Context) {
        if (!prefs(context).getBoolean(REMOTE_LENT, false) || ShizukuLink.state.value != ShizukuLink.State.READY) return
        if (ShizukuLink.ask("failed") { it.setUp(PhoneHelper.JOB_REMOTE) }.isEmpty()) prefs(context).edit().remove(REMOTE_LENT).apply() // not interface text
    }

    /** While off, ends this process as soon as nobody looks at it and Android doesn't need it. */
    @Synchronized fun leaveWhenUnused(context: Context) {
        if (!StartOnBoot.paused(context)) return
        leaving?.cancel()
        leaving = scope.launch {
            for (wait in EXIT_CHECKS_MS) {
                delay(wait)
                if (!StartOnBoot.paused(context) || ConnectionRepository.state.value.running) return@launch
                val mine = ActivityManager.RunningAppProcessInfo().also(ActivityManager::getMyMemoryState)
                if (!tileHeld && mine.importance >= ActivityManager.RunningAppProcessInfo.IMPORTANCE_CACHED) Process.killProcess(Process.myPid())
            }
        }
    }

    /** The tile is only drawn again when it changes, so opening the panel doesn't start OneConnect. */
    fun refreshTile(context: Context) {
        runCatching { TileService.requestListeningState(context, ComponentName(context, PauseTileService::class.java)) }
    }

    fun tileAdded(context: Context) = prefs(context).getBoolean(TILE, false)
    fun setTileAdded(context: Context, added: Boolean) = prefs(context).edit().putBoolean(TILE, added).apply()

    /** Puts the tile in the panel: by itself with the helper, else Android asks. False when neither works. */
    suspend fun addTile(context: Context): Boolean {
        if (ShizukuLink.ask(false) { it.addTile() }) { setTileAdded(context, true); return true }
        if (Build.VERSION.SDK_INT < 33) return false
        return runCatching {
            context.getSystemService(StatusBarManager::class.java).requestAddTileService(ComponentName(context, PauseTileService::class.java),
                context.getString(R.string.app_name), Icon.createWithResource(context, R.drawable.ic_notification), context.mainExecutor) { result ->
                if (result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED || result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED) setTileAdded(context, true)
            }
        }.isSuccess
    }
}
