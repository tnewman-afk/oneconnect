package app.oneconnect.android

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.view.View
import android.widget.RemoteViews

/**
 * Home-screen widget for the first paired device: its name, connection and
 * battery, Send clipboard, and Ring when that device allows it. Redrawn by
 * the connection service when what it shows changes.
 */
class DeviceWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        rendered = null
        update(context, ConnectionRepository.state.value)
    }

    companion object {
        private var rendered: List<Any?>? = null

        fun update(context: Context, state: AppState) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = runCatching { manager.getAppWidgetIds(ComponentName(context, DeviceWidget::class.java)) }.getOrNull() ?: return
            if (ids.isEmpty()) return
            val peer = state.snapshot.peers.firstOrNull { it.paired }
            val online = peer != null && state.running && peer.online
            val canRing = online && peer.supports("ring") && peer.allows("ring") == true
            val battery = peer?.battery?.level?.takeIf { online }
            // Only redraw when something shown changed.
            val shown = listOf(peer?.id, peer?.name, online, canRing, battery)
            if (shown == rendered) return
            rendered = shown
            val views = RemoteViews(context.packageName, R.layout.widget_device)
            val open = Intent(context, MainActivity::class.java).apply { peer?.let { putExtra(MainActivity.EXTRA_DEVICE, it.id) }; flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP }
            views.setOnClickPendingIntent(R.id.widget_root, PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            if (peer == null) {
                views.setTextViewText(R.id.widget_name, context.getString(R.string.widget_none))
                views.setTextViewText(R.id.widget_status, "")
                views.setViewVisibility(R.id.widget_clipboard, View.GONE)
                views.setViewVisibility(R.id.widget_ring, View.GONE)
            } else {
                views.setTextViewText(R.id.widget_name, peer.name)
                val status = if (online) context.getString(R.string.status_connected) else context.getString(R.string.widget_offline)
                views.setTextViewText(R.id.widget_status, battery?.let { "$status · $it%" } ?: status)
                views.setViewVisibility(R.id.widget_clipboard, if (online) View.VISIBLE else View.GONE)
                views.setOnClickPendingIntent(R.id.widget_clipboard, PendingIntent.getActivity(context, 1, Intent(context, ClipboardActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE))
                views.setViewVisibility(R.id.widget_ring, if (canRing) View.VISIBLE else View.GONE)
                val ring = Intent(context, ConnectionService::class.java).setAction(ConnectionService.RING_DEVICE).putExtra("peerId", peer.id)
                views.setOnClickPendingIntent(R.id.widget_ring, PendingIntent.getService(context, 2, ring, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            }
            runCatching { manager.updateAppWidget(ids, views) }
        }
    }
}
