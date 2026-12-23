package app.oneconnect.android

import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat

/**
 * One Direct Share target per added device, so the share sheet offers
 * "Pixel 9" itself. Updated whenever a device is added, renamed or forgotten.
 */
object DeviceShortcuts {
    const val SHARE_CATEGORY = "app.oneconnect.android.category.SHARE_TARGET"
    private const val PREFIX = "device-"
    private var published: List<Pair<String, String>>? = null

    fun peerId(shortcutId: String?): String? = shortcutId?.takeIf { it.startsWith(PREFIX) }?.removePrefix(PREFIX)

    fun publish(context: Context, peers: List<Peer>) {
        val paired = peers.filter { it.paired }.map { it.id to it.name }
        if (paired == published) return
        published = paired
        runCatching {
            val limit = ShortcutManagerCompat.getMaxShortcutCountPerActivity(context).coerceAtMost(4)
            val shortcuts = paired.take(limit).mapIndexed { rank, (id, name) ->
                ShortcutInfoCompat.Builder(context, PREFIX + id)
                    .setShortLabel(name).setLongLabel(name).setRank(rank).setLongLived(true)
                    .setIcon(IconCompat.createWithResource(context, R.drawable.ic_oneconnect))
                    .setCategories(setOf(SHARE_CATEGORY))
                    .setIntent(Intent(context, MainActivity::class.java).setAction(Intent.ACTION_VIEW).putExtra(MainActivity.EXTRA_DEVICE, id))
                    .build()
            }
            ShortcutManagerCompat.setDynamicShortcuts(context, shortcuts)
            val removed = ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_PINNED)
                .map { it.id }.filter { it.startsWith(PREFIX) && it.removePrefix(PREFIX) !in paired.map { (id, _) -> id } }
            if (removed.isNotEmpty()) ShortcutManagerCompat.disableShortcuts(context, removed, context.getString(R.string.device_fallback_name))
        }
    }
}

/** Quick Settings tile: send this phone's clipboard to your connected device. */
class ClipboardTileService : TileService() {
    override fun onClick() {
        super.onClick()
        openAndCollapse(Intent(this, ClipboardActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

/**
 * Quick Settings (Control Center on Xiaomi) tile: OneConnect on or off. Off
 * leaves nothing running; see [PowerOff]. The tile keeps its look without this
 * process, which starts only for a tap or when the state changes.
 */
class PauseTileService : TileService() {
    override fun onCreate() { super.onCreate(); PowerOff.tileHeld = true }
    override fun onDestroy() { PowerOff.tileHeld = false; PowerOff.leaveWhenUnused(applicationContext); super.onDestroy() }
    override fun onTileAdded() { PowerOff.setTileAdded(this, true); show(!StartOnBoot.paused(this)) }
    override fun onTileRemoved() { PowerOff.setTileAdded(this, false) }

    override fun onStartListening() {
        super.onStartListening()
        show(!StartOnBoot.paused(this))
    }

    override fun onClick() {
        super.onClick()
        val turnOn = StartOnBoot.paused(this)
        // Shown at once; the service confirms it.
        show(turnOn)
        if (!turnOn) {
            ConnectionRepository.dismissConnectionFlow()
            startService(Intent(this, ConnectionService::class.java).setAction(ConnectionService.STOP))
        } else if (!LocalNetworkAccess.granted(this) || runCatching { startForegroundService(Intent(this, ConnectionService::class.java)) }.isFailure) {
            // Android refused a start from here, or needs an answer first: open the app, which may.
            openAndCollapse(Intent(this, MainActivity::class.java).setAction(MainActivity.RESUME).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }

    private fun show(on: Boolean) {
        val tile = qsTile ?: return
        tile.state = if (on) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.label = getString(R.string.app_name)
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = getString(if (on) R.string.phone_tile_on else R.string.phone_tile_off)
        tile.updateTile()
    }
}

private fun TileService.openAndCollapse(intent: Intent) {
    if (Build.VERSION.SDK_INT >= 34) {
        startActivityAndCollapse(android.app.PendingIntent.getActivity(this, 0, intent, android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT))
    } else {
        @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
        startActivityAndCollapse(intent)
    }
}
