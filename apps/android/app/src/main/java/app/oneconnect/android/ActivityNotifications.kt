package app.oneconnect.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import kotlinx.serialization.Serializable
import org.json.JSONObject

@Serializable data class NotificationOptions(
    val media: Boolean = true, val transfers: Boolean = true, val liveUpdates: Boolean = true,
    val xiaomiIsland: Boolean = true, val showDetails: Boolean = true, val mediaPeerId: String = "",
) {
    fun save(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit()
        .putString("notification_options", wireJson.encodeToString(this)).apply()
    companion object {
        fun load(context: Context) = runCatching {
            wireJson.decodeFromString<NotificationOptions>(context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)
                .getString("notification_options", null) ?: "{}")
        }.getOrDefault(NotificationOptions())
    }
}

/** System media controls represent remote playback; this never takes local audio focus. */
class ActivityNotifications(private val context: Context, private val send: (RemoteMedia, String, Long) -> Unit) : AutoCloseable {
    private val manager = context.getSystemService(NotificationManager::class.java)
    private var bound: RemoteMedia? = null
    private var transferKey: String? = null
    private var mediaKey: String? = null
    private var mediaPostedAt = 0L
    private val session = MediaSession(context, "OneConnect remote media").apply { // not interface text: a debug tag
        setPlaybackToRemote(object : VolumeProvider(VOLUME_CONTROL_FIXED, 0, 0) {})
        setCallback(object : MediaSession.Callback() {
            private fun action(name: String, position: Long = 0) { bound?.let { send(it, name, position) } }
            override fun onPlay() = action("play")
            override fun onPause() = action("pause")
            override fun onSkipToNext() = action("next")
            override fun onSkipToPrevious() = action("previous")
            override fun onSeekTo(pos: Long) = action("seek", pos)
            override fun onFastForward() { bound?.let { action("seek", (it.status.positionMs + 15000).coerceAtMost(it.status.durationMs)) } }
            override fun onRewind() { bound?.let { action("seek", (it.status.positionMs - 15000).coerceAtLeast(0)) } }
        })
    }
    init {
        manager.createNotificationChannel(NotificationChannel(MEDIA_CHANNEL, context.getString(R.string.phone_channel_media), NotificationManager.IMPORTANCE_LOW))
    }

    fun update(state: AppState, base: Notification): Notification? {
        val options = NotificationOptions.load(context)
        updateMedia(state, options)
        val active = state.snapshot.transfers.firstOrNull { !it.isFinished() }
        val queue = state.sendQueue
        if (!options.transfers || (active == null && !queue.active)) {
            if (transferKey == "idle") return null
            transferKey = "idle"
            return base
        }
        val title = context.getString(when { queue.cancelling -> R.string.phone_notify_stopping; active?.direction == "receive" -> R.string.phone_notify_receiving; else -> R.string.phone_notify_sending })
        val detail = if (options.showDetails) active?.fileName ?: queue.files.firstOrNull { it.status in listOf("preparing", "waiting", "waiting_device", "sending") }?.fileName?.ifEmpty { context.getString(R.string.phone_selected_file) } ?: queue.receipt().resolve(context.resources)
            else context.getString(R.string.phone_notify_in_progress)
        val progress = active?.takeIf { it.totalBytes > 0 }?.let { (it.transferredBytes * 100 / it.totalBytes).toInt().coerceIn(0, 100) }
        val key = listOf(title, detail, progress, queue.active, active?.id, options.liveUpdates, options.xiaomiIsland, options.showDetails).toString()
        if (key == transferKey) return null
        transferKey = key
        val builder = Notification.Builder(context, "connections").setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title).setContentText(detail).setContentIntent(open()).setOngoing(true).setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_PROGRESS).setVisibility(if (options.showDetails) Notification.VISIBILITY_PRIVATE else Notification.VISIBILITY_PUBLIC)
            .setProgress(100, progress ?: 0, progress == null)
        if (Build.VERSION.SDK_INT >= 36) builder.setShortCriticalText(if (progress == null) context.getString(R.string.phone_files) else context.getString(R.string.transfer_percent, progress.toString()))
        if (queue.active) builder.addAction(Notification.Action.Builder(null, context.getString(R.string.phone_queue_stop), serviceAction(ConnectionService.STOP_QUEUE, 81)).build())
        else if (active != null) builder.addAction(Notification.Action.Builder(null, context.getString(R.string.action_cancel), serviceAction(ConnectionService.CANCEL_TRANSFER, 82, "transferId" to active.id)).build())
        if (Build.VERSION.SDK_INT >= 36 && options.liveUpdates) builder.addExtras(Bundle().apply { putBoolean("android.requestPromotedOngoing", true) })
        val notification = builder.build()
        XiaomiIsland.attach(context, notification, options, title, detail, progress)
        return notification
    }

    private fun updateMedia(state: AppState, options: NotificationOptions) {
        val media = state.snapshot.media.filter { item ->
            state.running && state.snapshot.peers.any { it.id == item.peerId && it.paired && it.online } &&
                System.currentTimeMillis() / 1000 - item.updatedAt in 0..10 &&
                (options.mediaPeerId.isBlank() || options.mediaPeerId == item.peerId)
        }.let { candidates -> candidates.find { it.peerId == bound?.peerId } ?: candidates.find { it.status.playing } ?: candidates.firstOrNull() }
        if (!options.media || media == null) {
            bound = null; mediaKey = null; session.isActive = false; session.setMetadata(null); session.setPlaybackState(null)
            manager.cancel(MEDIA_ID); return
        }
        bound = media
        val status = media.status
        val device = state.snapshot.peers.find { it.id == media.peerId }?.name ?: context.getString(R.string.device_fallback_name)
        val title = context.getString(R.string.media_on_device, device).let { generic -> if (options.showDetails) status.title.ifBlank { generic } else generic }
        session.setMetadata(MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, if (options.showDetails) status.artist else device)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, status.durationMs).build())
        val actions = status.actions.fold(0L) { value, action -> value or when (action) {
            "play" -> PlaybackState.ACTION_PLAY; "pause" -> PlaybackState.ACTION_PAUSE
            "next" -> PlaybackState.ACTION_SKIP_TO_NEXT; "previous" -> PlaybackState.ACTION_SKIP_TO_PREVIOUS
            "seek" -> PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_FAST_FORWARD or PlaybackState.ACTION_REWIND
            else -> 0L
        } }
        session.setPlaybackState(PlaybackState.Builder().setActions(actions)
            .setState(if (status.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, status.positionMs, if (status.playing) 1f else 0f, SystemClock.elapsedRealtime()).build())
        session.setSessionActivity(open())
        session.isActive = true
        val key = listOf(media.peerId, status.copy(positionMs = 0), options.showDetails, options.xiaomiIsland).toString()
        if (mediaKey == key && SystemClock.elapsedRealtime() - mediaPostedAt < 30000) return
        mediaKey = key
        mediaPostedAt = SystemClock.elapsedRealtime()
        val builder = Notification.Builder(context, MEDIA_CHANNEL).setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title).setContentText(if (options.showDetails) "${status.artist} · $device" else device)
            .setContentIntent(open()).setOnlyAlertOnce(true).setOngoing(status.playing)
            .setVisibility(Notification.VISIBILITY_PRIVATE).setCategory(Notification.CATEGORY_TRANSPORT)
        val buttons = mutableListOf<String>()
        if ("previous" in status.actions) buttons += "previous"
        if ((if (status.playing) "pause" else "play") in status.actions) buttons += if (status.playing) "pause" else "play"
        if ("next" in status.actions) buttons += "next"
        buttons.forEachIndexed { index, action ->
            val intent = serviceAction(ConnectionService.MEDIA_ACTION, 90 + index, "peerId" to media.peerId, "sessionId" to status.sessionId, "command" to action)
            val icon = when (action) { "pause" -> android.R.drawable.ic_media_pause; "play" -> android.R.drawable.ic_media_play; "previous" -> android.R.drawable.ic_media_previous; else -> android.R.drawable.ic_media_next }
            builder.addAction(Notification.Action.Builder(android.graphics.drawable.Icon.createWithResource(context, icon), action.replaceFirstChar(Char::uppercase), intent).build())
        }
        builder.setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(*buttons.indices.toList().toIntArray()))
        val notification = builder.build()
        XiaomiIsland.attach(context, notification, options, title, device, null)
        runCatching { manager.notify(MEDIA_ID, notification) }
    }

    private fun open() = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    private fun serviceAction(action: String, code: Int, vararg extras: Pair<String, String>): PendingIntent {
        val intent = Intent(context, ConnectionService::class.java).setAction(action)
        extras.forEach { (key, value) -> intent.putExtra(key, value) }
        return PendingIntent.getService(context, code, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
    override fun close() { bound = null; session.isActive = false; session.release(); manager.cancel(MEDIA_ID) }
    companion object { private const val MEDIA_CHANNEL = "remote-media"; private const val MEDIA_ID = 5 }
}

/** Documented client-side HyperOS payload. Xiaomi decides eligibility for the signed app. */
object XiaomiIsland {
    /** HyperOS sets this system property; other Xiaomi firmware and other brands do not. */
    val supported: Boolean by lazy {
        runCatching {
            Class.forName("android.os.SystemProperties").getMethod("get", String::class.java)
                .invoke(null, "ro.mi.os.version.name") as? String
        }.getOrNull().orEmpty().isNotBlank()
    }
    fun attach(context: Context, notification: Notification, options: NotificationOptions, title: String, detail: String, progress: Int?) {
        if (!options.xiaomiIsland || !supported) return
        val text = if (options.showDetails) detail.take(80) else "OneConnect"
        val iconKey = "miui.focus.pic_oneconnect"
        val picture = JSONObject().put("type", 1).put("pic", iconKey)
        val info = JSONObject().put("title", if (progress == null) title.take(40) else "$progress%").put("content", text)
        val big = JSONObject().put("imageTextInfoLeft", JSONObject().put("type", 1).put("picInfo", picture).put("textInfo", info))
        val island = JSONObject().put("islandProperty", 1).put("islandTimeout", 60).put("bigIslandArea", big)
            .put("smallIslandArea", JSONObject().put("picInfo", picture))
        val params = JSONObject().put("protocol", 1).put("business", "oneconnect").put("updatable", true)
            .put("enableFloat", false).put("islandFirstFloat", false).put("filterWhenNoPermission", false)
            .put("ticker", title.take(30)).put("aodTitle", title.take(30)).put("param_island", island)
            .put("baseInfo", JSONObject().put("type", 2).put("title", title.take(40)).put("content", text))
        if (progress != null) params.put("progressInfo", JSONObject().put("progress", progress.coerceIn(0, 100)).put("colorProgress", "#5FE0CD").put("colorProgressEnd", "#CEF780"))
        val actions = Bundle()
        notification.actions?.take(3)?.let { buttons ->
            val descriptors = org.json.JSONArray()
            buttons.forEachIndexed { index, button ->
                val key = "miui.focus.action_$index"
                actions.putParcelable(key, button)
                descriptors.put(JSONObject().put("type", 0).put("action", key))
            }
            if (descriptors.length() > 0) params.put("actions", descriptors)
        }
        notification.extras.putBundle("miui.focus.actions", actions)
        val drawable = context.getDrawable(R.drawable.ic_notification) ?: return
        val bitmap = android.graphics.Bitmap.createBitmap(64, 64, android.graphics.Bitmap.Config.ARGB_8888)
        drawable.setBounds(0, 0, 64, 64); drawable.draw(android.graphics.Canvas(bitmap))
        notification.extras.putString("miui.focus.param", JSONObject().put("param_v2", params).toString())
        notification.extras.putBundle("miui.focus.pics", Bundle().apply { putParcelable(iconKey, bitmap) })
    }
}
