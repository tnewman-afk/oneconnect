package app.oneconnect.android

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull

/**
 * PC → phone notifications (4.13): notifications a PC shares with this phone
 * (Linux PCs share other apps' notifications with devices they allow) show
 * here as Android notifications. Swiping one away dismisses it on the PC's
 * list; "Don't show" asks the PC to stop sending that app's.
 */
internal class PcNotifications(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)
    private val posted = mutableSetOf<String>()

    init {
        manager.createNotificationChannel(NotificationChannel(CHANNEL, context.getString(R.string.pc_notes_channel), NotificationManager.IMPORTANCE_DEFAULT))
    }

    fun update(snapshot: Snapshot) {
        val shown = shownFrom(snapshot)
        shown.filter { it.state.id !in posted }.forEach(::post)
        (posted - shown.map { it.state.id }.toSet()).forEach { manager.cancel(TAG, it.hashCode()) }
        posted.clear(); posted.addAll(shown.map { it.state.id })
    }

    private fun post(item: Shown) {
        val body = item.state.body as? JsonObject ?: return
        val field = { name: String -> (body[name] as? JsonPrimitive)?.contentOrNull.orEmpty() }
        val app = field("appName").ifBlank { field("app") }
        val title = field("title").ifBlank { app }
        val builder = NotificationCompat.Builder(context, CHANNEL).setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title).setContentText(field("text")).setStyle(NotificationCompat.BigTextStyle().bigText(field("text")))
            .setSubText(context.getString(R.string.pc_notes_from, app, item.device))
            .setWhen(((body["time"] as? JsonPrimitive)?.longOrNull ?: 0) * 1000).setShowWhen(true)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE).setAutoCancel(true)
            .setContentIntent(PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
            .setDeleteIntent(service(ConnectionService.DISMISS_PC_NOTE, item, "key" to item.state.key))
            .addAction(0, context.getString(R.string.pc_notes_mute, app), service(ConnectionService.MUTE_PC_APP, item, "app" to field("app")))
        runCatching { manager.notify(TAG, item.state.id.hashCode(), builder.build()) }
    }

    private fun service(action: String, item: Shown, extra: Pair<String, String>): PendingIntent {
        val intent = Intent(context, ConnectionService::class.java).setAction(action)
            .putExtra("peerId", item.state.peerId).putExtra(extra.first, extra.second)
        return PendingIntent.getService(context, (action + item.state.id).hashCode(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    fun close() { posted.forEach { manager.cancel(TAG, it.hashCode()) }; posted.clear() }

    data class Shown(val state: ChannelState, val device: String)

    companion object {
        private const val CHANNEL = "pc-notifications"
        private const val TAG = "pc-note"

        /** Notifications shared by paired PCs (phones' own are shown on PCs, not here). */
        fun shownFrom(snapshot: Snapshot): List<Shown> = snapshot.channels
            .filter { it.channel == "notifications" }
            .mapNotNull { state -> snapshot.peers.find { it.id == state.peerId && it.paired && it.platform != "android" }?.let { Shown(state, it.name) } }
    }
}
