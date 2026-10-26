package app.oneconnect.android

import android.content.Context
import android.content.Intent
import android.os.Build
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
        val intent = Intent(this, ClipboardActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(android.app.PendingIntent.getActivity(this, 0, intent, android.app.PendingIntent.FLAG_IMMUTABLE))
        } else {
            @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
            startActivityAndCollapse(intent)
        }
    }
}
