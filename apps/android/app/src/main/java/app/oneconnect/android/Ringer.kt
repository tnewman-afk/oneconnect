package app.oneconnect.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Handler
import android.os.Looper

/**
 * Rings this phone for a device allowed to: the alarm sound on the alarm
 * stream (heard in silent mode), a notification with Stop, and an automatic
 * stop after [LIMIT_MS]. The engine has already checked the grant.
 */
internal class Ringer(private val context: Context, private val stop: (peerId: String) -> Unit) : AutoCloseable {
    private var player: MediaPlayer? = null
    private var ringing: String? = null
    private var volumeBefore: Int? = null
    private val audio = context.getSystemService(android.media.AudioManager::class.java)
    private val vibrator = context.getSystemService(android.os.Vibrator::class.java)
    private val handler = Handler(Looper.getMainLooper())
    private val timeout = Runnable { ringing?.let { peer -> silence(); stop(peer) } }
    private val manager = context.getSystemService(NotificationManager::class.java)

    init {
        manager.createNotificationChannel(NotificationChannel(CHANNEL, context.getString(R.string.phone_channel_ring), NotificationManager.IMPORTANCE_HIGH).apply {
            setSound(null, null) // The ring itself is the sound.
        })
    }

    /** Called on every engine change. */
    fun update(snapshot: Snapshot) {
        val ring = snapshot.actions.firstOrNull { it.incoming && it.kind == "ring" }
        when {
            ring == null -> silence()
            ring.peerId != ringing -> start(ring.peerId, snapshot.peers.find { it.id == ring.peerId }?.name ?: context.getString(R.string.device_fallback_name))
        }
    }

    private fun start(peerId: String, device: String) {
        silence()
        ringing = peerId
        handler.postDelayed(timeout, LIMIT_MS)
        val uri = RingtoneManager.getActualDefaultRingtoneUri(context, RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getActualDefaultRingtoneUri(context, RingtoneManager.TYPE_RINGTONE)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
        // A phone someone is looking for may have its alarm turned right down.
        runCatching {
            val stream = android.media.AudioManager.STREAM_ALARM
            val loud = audio.getStreamMaxVolume(stream) * 4 / 5
            val now = audio.getStreamVolume(stream)
            if (now < loud) { audio.setStreamVolume(stream, loud, 0); volumeBefore = now }
        }
        runCatching { vibrator?.vibrate(android.os.VibrationEffect.createWaveform(longArrayOf(0, 600, 400), 0)) }
        player = runCatching {
            MediaPlayer().apply {
                setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
                setDataSource(context, uri)
                isLooping = true
                prepare()
                start()
            }
        }.getOrNull()
        val stopIntent = PendingIntent.getService(context, 90, Intent(context, ConnectionService::class.java).setAction(ConnectionService.STOP_RING).putExtra("peerId", peerId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val open = PendingIntent.getActivity(context, 91, Intent(context, MainActivity::class.java).putExtra(MainActivity.EXTRA_DEVICE, peerId).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        runCatching {
            manager.notify(NOTIFICATION_ID, Notification.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(context.getString(R.string.phone_ringing, device))
                .setContentText(context.getString(R.string.notify_ringing_body, device))
                .setCategory(Notification.CATEGORY_ALARM)
                .setContentIntent(open)
                .setDeleteIntent(stopIntent)
                .setOngoing(true)
                .addAction(Notification.Action.Builder(null, context.getString(R.string.notify_stop), stopIntent).build())
                .build())
        }
    }

    private fun silence() {
        handler.removeCallbacks(timeout)
        player?.let { runCatching { it.stop() }; it.release() }
        player = null
        runCatching { vibrator?.cancel() }
        volumeBefore?.let { before -> runCatching { audio.setStreamVolume(android.media.AudioManager.STREAM_ALARM, before, 0) } }
        volumeBefore = null
        if (ringing != null) manager.cancel(NOTIFICATION_ID)
        ringing = null
    }

    override fun close() = silence()

    companion object {
        const val LIMIT_MS = 30_000L
        private const val CHANNEL = "ringing"
        private const val NOTIFICATION_ID = 77
    }
}
