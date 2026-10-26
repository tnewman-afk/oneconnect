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
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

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
    private var lastConnected: List<String>? = null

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
                if (ConnectionRepository.stop(owner, reason = "paused")) {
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
                    lastMessageId = ConnectionRepository.state.value.snapshot.received.lastOrNull()?.id
                    // Engine changes are pushed; nothing here polls.
                    launch { ConnectionRepository.pumpEvents() }
                    watchNetwork()
                    ConnectionRepository.state.map { it.snapshot to it.sendQueue }.distinctUntilChanged().collect { (snapshot, _) ->
                        val pairing = snapshot.pairingRequests.firstOrNull()
                        if (pairing != null && pairing.id != lastPairingId) {
                            notifyAlert(2, "${pairing.peerName} wants to connect", "Check the code to add it.", action = "Review")
                            lastPairingId = pairing.id
                        }
                        if (pairing == null && lastPairingId != null) {
                            getSystemService(NotificationManager::class.java).cancel(2)
                            lastPairingId = null
                        }
                        val message = snapshot.received.lastOrNull { it.kind !in listOf("clipboard", "clipboardSync") }
                        if (message != null && message.id != lastMessageId) {
                            val sender = snapshot.peers.find { it.id == message.peerId }?.name ?: "Your device"
                            val link = message.kind == "link"
                            // The lock screen shows who sent it, never the content.
                            notifyAlert(3, if (link) "$sender sent a link" else sender, message.text.take(200), private = true)
                            lastMessageId = message.id
                        }
                        val connected = snapshot.peers.filter { it.paired && it.online }.map { it.name }
                        if (connected != lastConnected) {
                            lastConnected = connected
                            getSystemService(NotificationManager::class.java).notify(1, notification())
                        }
                        withContext(Dispatchers.Main.immediate) {
                            ClipboardSync.receive(applicationContext, snapshot)
                            activityNotifications?.update(ConnectionRepository.state.value, notification())?.let { updated ->
                                getSystemService(NotificationManager::class.java).notify(1, updated)
                            }
                        }
                        val received = snapshot.transfers.filter { it.direction == "receive" && it.status == "complete" }
                        received.filter { it.id !in completedFiles }.forEach { file ->
                            val sender = snapshot.peers.find { it.id == file.peerId }?.name ?: "your device"
                            notifyAlert(4, "${file.fileName} from $sender", "Tap to save or share it.", private = true)
                        }
                        completedFiles.clear()
                        completedFiles.addAll(received.map { it.id })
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
        val connected = lastConnected.orEmpty()
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(when (connected.size) {
                0 -> "Waiting for your devices"
                1 -> "Connected to ${connected[0]}"
                else -> "Connected to ${connected.size} devices"
            })
            .setContentText(if (connected.isEmpty()) "Nearby devices can find this phone" else connected.joinToString(", "))
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, "Pause", stop)
            .build()
    }

    private fun notifyAlert(id: Int, title: String, body: String, private: Boolean = false, action: String? = null) {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        runCatching {
            val builder = NotificationCompat.Builder(this, ALERT_CHANNEL)
                .setSmallIcon(R.drawable.ic_notification).setContentTitle(title).setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body)).setContentIntent(open).setAutoCancel(true)
            if (private) builder.setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setPublicVersion(NotificationCompat.Builder(this, ALERT_CHANNEL).setSmallIcon(R.drawable.ic_notification).setContentTitle("OneConnect").setContentText("New item from your device").build())
            if (action != null) builder.addAction(0, action, open)
            getSystemService(NotificationManager::class.java).notify(id, builder.build())
        }
    }

    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    /** A new network or address: announce and dial known devices at once. */
    private fun watchNetwork() {
        val connectivity = getSystemService(ConnectivityManager::class.java) ?: return
        var pending: Job? = null
        val changed = {
            pending?.cancel()
            pending = scope.launch { delay(500); ConnectionRepository.networkChanged() }
        }
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) { changed() }
            override fun onLinkPropertiesChanged(network: Network, properties: LinkProperties) { changed() }
            override fun onLost(network: Network) { changed() }
        }
        runCatching { connectivity.registerDefaultNetworkCallback(callback) }.onSuccess { networkCallback = callback }
    }

    override fun onDestroy() {
        destroyed = true
        networkCallback?.let { callback -> runCatching { getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(callback) } }
        networkCallback = null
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
