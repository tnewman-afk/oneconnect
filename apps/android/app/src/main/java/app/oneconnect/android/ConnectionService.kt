package app.oneconnect.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.Manifest
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.*

class ConnectionService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var multicast: WifiManager.MulticastLock? = null
    private var started = false
    private var lastPairingId: String? = null
    private var lastMessageId: String? = null
    private val completedFiles = mutableSetOf<String>()
    private val owner = java.util.UUID.randomUUID().toString()
    private var batteryObserver: BatteryObserver? = null
    private var destroyed = false
    private var activityNotifications: ActivityNotifications? = null

    override fun onCreate() {
        super.onCreate()
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Device connections", NotificationManager.IMPORTANCE_LOW))
        manager.createNotificationChannel(NotificationChannel(ALERT_CHANNEL, "Pairing and shared items", NotificationManager.IMPORTANCE_DEFAULT))
        activityNotifications = ActivityNotifications(this) { media, action, position ->
            scope.launch { ConnectionRepository.command("mediaCommand", "peerId" to media.peerId, "sessionId" to media.status.sessionId,
                "command" to action, "positionMs" to position.toString()) }
        }
        ServiceCompat.startForeground(this, 1, notification(), if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            STOP_QUEUE -> { ConnectionRepository.cancelFileQueue(); return START_NOT_STICKY }
            CANCEL_TRANSFER -> { intent.getStringExtra("transferId")?.let { id -> scope.launch { ConnectionRepository.command("cancelTransfer", "transferId" to id) } }; return START_NOT_STICKY }
            MEDIA_ACTION -> {
                val peer = intent.getStringExtra("peerId").orEmpty()
                val session = intent.getStringExtra("sessionId").orEmpty()
                val command = intent.getStringExtra("command").orEmpty()
                scope.launch { ConnectionRepository.command("mediaCommand", "peerId" to peer, "sessionId" to session, "command" to command, "positionMs" to "0") }
                return START_NOT_STICKY
            }
        }
        if (intent?.action == STOP) {
            scope.launch {
                if (ConnectionRepository.stop(owner)) {
                    withContext(Dispatchers.Main.immediate) {
                        batteryObserver?.close()
                        batteryObserver = null
                        stopForeground(STOP_FOREGROUND_REMOVE)
                        stopSelf()
                    }
                }
            }
            return START_NOT_STICKY
        }
        if (!started) {
            started = true
            scope.launch {
                try {
                    (applicationContext.getSystemService(WIFI_SERVICE) as? WifiManager)?.let { wifi ->
                        multicast = wifi.createMulticastLock("oneconnect-discovery").apply { setReferenceCounted(false); acquire() }
                    }
                    ConnectionRepository.start(applicationContext, owner)
                    withContext(Dispatchers.Main.immediate) {
                        if (!destroyed && ConnectionRepository.state.value.running) {
                            batteryObserver = BatteryObserver(applicationContext, scope, owner).also { it.start() }
                        }
                    }
                    lastMessageId = ConnectionRepository.state.value.snapshot.messages.lastOrNull()?.id
                    while (isActive) {
                        ConnectionRepository.refresh()
                        val snapshot = ConnectionRepository.state.value.snapshot
                        val pairing = snapshot.pairingRequests.firstOrNull()
                        if (pairing != null && pairing.id != lastPairingId) {
                            notifyAlert(2, "Pair with ${pairing.peerName}?", "Open OneConnect to compare the code.")
                            lastPairingId = pairing.id
                        }
                        if (pairing == null && lastPairingId != null) {
                            getSystemService(NotificationManager::class.java).cancel(2)
                            lastPairingId = null
                        }
                        val message = snapshot.messages.lastOrNull { it.kind !in listOf("clipboard", "clipboardSync") }
                        if (message != null && message.id != lastMessageId) {
                            notifyAlert(3, "Text received", "Open OneConnect to read it.")
                            lastMessageId = message.id
                        }
                        withContext(Dispatchers.Main.immediate) {
                            ClipboardSync.receive(applicationContext, snapshot)
                            activityNotifications?.update(ConnectionRepository.state.value, notification())?.let { updated ->
                                getSystemService(NotificationManager::class.java).notify(1, updated)
                            }
                        }
                        val received = snapshot.transfers.filter { it.direction == "receive" && it.status == "complete" }
                        received.filter { it.id !in completedFiles }.forEach { notifyAlert(4, "File received", "Open OneConnect to save or share it.") }
                        completedFiles.clear()
                        completedFiles.addAll(received.map { it.id })
                        delay(when {
                            snapshot.transfers.any { !it.isFinished() } || ConnectionRepository.state.value.sendQueue.active -> 500L
                            snapshot.media.any { it.status.playing } -> 500L
                            snapshot.media.isNotEmpty() -> 1000L
                            else -> 2000L
                        })
                    }
                } catch (error: Throwable) {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                }
            }
        }
        // Reconnection requires a user action after Android stops the service.
        return START_NOT_STICKY
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val stop = PendingIntent.getService(this, 1, Intent(this, ConnectionService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("OneConnect is ready")
            .setContentText("Nearby devices can find this phone")
            .setContentIntent(open)
            .setOngoing(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, "Disconnect", stop)
            .build()
    }

    private fun notifyAlert(id: Int, title: String, body: String) {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        runCatching {
            getSystemService(NotificationManager::class.java).notify(id, NotificationCompat.Builder(this, ALERT_CHANNEL)
                .setSmallIcon(R.drawable.ic_notification).setContentTitle(title).setContentText(body).setContentIntent(open).setAutoCancel(true).build())
        }
    }

    override fun onDestroy() {
        destroyed = true
        activityNotifications?.close()
        activityNotifications = null
        batteryObserver?.close()
        batteryObserver = null
        multicast?.let { if (it.isHeld) it.release() }
        scope.cancel()
        // Android may destroy a foreground service; release native sockets and runtime too.
        CoroutineScope(Dispatchers.IO).launch { ConnectionRepository.stop(owner) }
        super.onDestroy()
    }
    override fun onBind(intent: Intent?): IBinder? = null
    companion object {
        const val STOP_QUEUE = "app.oneconnect.android.STOP_QUEUE"
        const val CANCEL_TRANSFER = "app.oneconnect.android.CANCEL_TRANSFER"
        const val MEDIA_ACTION = "app.oneconnect.android.MEDIA_ACTION"
        const val STOP = "app.oneconnect.android.STOP"
        private const val CHANNEL = "connections"
        private const val ALERT_CHANNEL = "shared-items"
    }
}
