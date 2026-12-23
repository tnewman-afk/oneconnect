package app.oneconnect.android

import android.app.Notification
import android.app.RemoteInput
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationManagerCompat
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

/**
 * Notification access: shares this phone's notifications and what's playing
 * with devices it allows, and carries out their replies, actions, dismissals
 * and playback commands. The engine only sends to allowed devices; requests
 * that act here are checked again before they reach this listener.
 */
class PhoneListener : NotificationListenerService() {
    private val main = Handler(Looper.getMainLooper())
    private var controller: MediaController? = null
    private val playback = object : MediaController.Callback() {
        override fun onPlaybackStateChanged(state: PlaybackState?) = shareMedia()
        override fun onMetadataChanged(metadata: MediaMetadata?) = shareMedia()
        override fun onSessionDestroyed() = watchMedia()
    }
    private val sessions = MediaSessionManager.OnActiveSessionsChangedListener { watchMedia() }

    override fun onListenerConnected() {
        instance = this
        // Off, and the phone restarted: Android connected this by itself. Let go again.
        if (StartOnBoot.paused(this)) { release(); PowerOff.leaveWhenUnused(applicationContext); return }
        shareAll()
        // Android brings this listener back after many kinds of stop, also without Shizuku.
        if (!ConnectionRepository.state.value.running && StartOnBoot.shouldStart(this))
            runCatching { startForegroundService(android.content.Intent(this, ConnectionService::class.java)) }
        runCatching { getSystemService(MediaSessionManager::class.java).addOnActiveSessionsChangedListener(sessions, component(this), main) }
        watchMedia()
    }

    /** Keeps the permission, but stops hearing of notifications until [reconnect]. */
    fun release() { runCatching { requestUnbind() } }

    override fun onListenerDisconnected() {
        if (instance === this) instance = null
        runCatching { getSystemService(MediaSessionManager::class.java).removeOnActiveSessionsChangedListener(sessions) }
        controller?.unregisterCallback(playback)
        controller = null
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) = share(sbn)

    override fun onNotificationRemoved(sbn: StatusBarNotification) {
        val key = sbn.key.takeIf { it.length <= 200 } ?: return
        ConnectionRepository.launch { ConnectionRepository.channelSet("notifications", key, null) }
    }

    /** Everything showing now, after access is granted or connections start. */
    fun shareAll() {
        runCatching { activeNotifications }.getOrNull()?.forEach(::share)
        shareMedia()
    }

    private fun share(sbn: StatusBarNotification) {
        val key = sbn.key.takeIf { it.length <= 200 } ?: return
        val notification = sbn.notification
        // A call's notification is ongoing but is the one a PC most needs.
        val call = Telephony.shownWhileOngoing(notification.category)
        val shown = (call || !sbn.isOngoing && sbn.isClearable) && sbn.packageName != packageName &&
            notification.flags and Notification.FLAG_GROUP_SUMMARY == 0 && sbn.packageName !in mutedApps(this)
        if (!shown) return
        val extras = notification.extras
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val text = (extras.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: extras.getCharSequence(Notification.EXTRA_TEXT))?.toString().orEmpty()
        if (title.isBlank() && text.isBlank()) return
        val app = runCatching { packageManager.getApplicationLabel(packageManager.getApplicationInfo(sbn.packageName, 0)).toString() }.getOrDefault(sbn.packageName)
        val body = buildJsonObject {
            put("app", sbn.packageName)
            put("appName", app.take(80))
            put("title", title.take(200))
            put("text", text.take(1000))
            put("time", sbn.postTime / 1000)
            Telephony.describe(this@PhoneListener, notification, title, this)
            putJsonArray("actions") {
                notification.actions.orEmpty().take(3).forEachIndexed { index, action ->
                    addJsonObject {
                        put("index", index)
                        put("title", action.title?.toString().orEmpty().take(40))
                        put("reply", action.remoteInputs?.any { it.allowFreeFormInput } == true)
                    }
                }
            }
        }
        ConnectionRepository.launch { ConnectionRepository.channelSet("notifications", key, body) }
    }

    /** Reply, run an action or dismiss, for a device this phone allows. */
    fun act(key: String, kind: String, body: JsonObject) {
        val sbn = runCatching { activeNotifications }.getOrNull()?.find { it.key == key } ?: return
        if (kind == "dismiss") { cancelNotification(key); return }
        val index = body["index"]?.toString()?.toIntOrNull() ?: return
        val action = sbn.notification.actions?.getOrNull(index) ?: return
        val reply = (body["text"] as? kotlinx.serialization.json.JsonPrimitive)?.content
        runCatching {
            if (kind == "reply" && reply != null) {
                val inputs = action.remoteInputs?.filter { it.allowFreeFormInput }.orEmpty()
                if (inputs.isEmpty()) return
                val results = Bundle().apply { inputs.forEach { putCharSequence(it.resultKey, reply.take(2000)) } }
                val intent = Intent()
                RemoteInput.addResultsToIntent(inputs.toTypedArray(), intent, results)
                action.actionIntent.send(this, 0, intent)
            } else action.actionIntent.send()
        }
    }

    private fun watchMedia() {
        controller?.unregisterCallback(playback)
        val all = runCatching { getSystemService(MediaSessionManager::class.java).getActiveSessions(component(this)) }.getOrNull().orEmpty()
        controller = (all.firstOrNull { it.playbackState?.state == PlaybackState.STATE_PLAYING } ?: all.firstOrNull())
            ?.also { it.registerCallback(playback, main) }
        shareMedia()
    }

    /** What's playing; sent again every few seconds by the service so devices know it's current. */
    fun mediaStatus(): MediaStatus? {
        val current = controller ?: return null
        val state = current.playbackState ?: return null
        val metadata = current.metadata
        val playing = state.state == PlaybackState.STATE_PLAYING
        val elapsed = if (playing) ((SystemClock.elapsedRealtime() - state.lastPositionUpdateTime) * state.playbackSpeed).toLong() else 0
        val duration = metadata?.getLong(MediaMetadata.METADATA_KEY_DURATION)?.coerceAtLeast(0) ?: 0
        val actions = buildList {
            if (state.actions and PlaybackState.ACTION_PLAY != 0L || state.actions and PlaybackState.ACTION_PLAY_PAUSE != 0L) add("play") // not interface text
            if (state.actions and PlaybackState.ACTION_PAUSE != 0L || state.actions and PlaybackState.ACTION_PLAY_PAUSE != 0L) add("pause") // not interface text
            if (state.actions and PlaybackState.ACTION_SKIP_TO_NEXT != 0L) add("next") // not interface text
            if (state.actions and PlaybackState.ACTION_SKIP_TO_PREVIOUS != 0L) add("previous") // not interface text
            if (state.actions and PlaybackState.ACTION_SEEK_TO != 0L && duration > 0) add("seek") // not interface text
        }
        return MediaStatus(
            sessionId = current.packageName,
            title = metadata?.getString(MediaMetadata.METADATA_KEY_TITLE).orEmpty().take(250),
            artist = metadata?.getString(MediaMetadata.METADATA_KEY_ARTIST).orEmpty().take(250),
            playing = playing,
            positionMs = (state.position + elapsed).coerceIn(0, if (duration > 0) duration else Long.MAX_VALUE),
            durationMs = duration,
            actions = actions,
        )
    }

    private fun shareMedia() {
        val status = mediaStatus()
        ConnectionRepository.launch { ConnectionRepository.updateLocalMedia(status) }
    }

    /** A command from a device allowed to control this phone's media. */
    fun control(command: MediaCommand): String? {
        val current = controller?.takeIf { it.packageName == command.sessionId } ?: return "Nothing is playing" // not interface text: engine-level reply
        val controls = current.transportControls
        when (command.action) {
            "play" -> controls.play()
            "pause" -> controls.pause()
            "next" -> controls.skipToNext()
            "previous" -> controls.skipToPrevious()
            "seek" -> controls.seekTo(command.positionMs)
            else -> return "Not supported" // not interface text: engine-level reply
        }
        return null
    }

    companion object {
        @Volatile var instance: PhoneListener? = null
            private set
        private const val MUTED = "muted_notification_apps"
        fun component(context: Context) = ComponentName(context, PhoneListener::class.java)
        fun hasAccess(context: Context) = context.packageName in NotificationManagerCompat.getEnabledListenerPackages(context)
        /** Asks Android to connect the listener when it is allowed but not connected. */
        fun reconnect(context: Context) { if (instance == null && hasAccess(context)) runCatching { requestRebind(component(context)) } }
        fun mutedApps(context: Context): Set<String> = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getStringSet(MUTED, emptySet()).orEmpty()
        /** Stop (or start again) sharing one app's notifications. */
        fun setMuted(context: Context, app: String, muted: Boolean) {
            val prefs = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)
            val next = mutedApps(context).toMutableSet().apply { if (muted) add(app) else remove(app) }
            prefs.edit().putStringSet(MUTED, next).apply()
            instance?.let { listener ->
                if (muted) runCatching { listener.activeNotifications }.getOrNull()?.filter { it.packageName == app }?.forEach { sbn ->
                    ConnectionRepository.launch { ConnectionRepository.channelSet("notifications", sbn.key, null) }
                } else listener.shareAll()
            }
        }
    }
}
