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
    private var lastPeers: Map<String, Peer> = emptyMap()
    private val offered = mutableSetOf<String>()
    private val owner = java.util.UUID.randomUUID().toString()
    private var batteryObserver: BatteryObserver? = null
    private var statusObserver: StatusObserver? = null
    private var phoneShare: PhoneShare? = null
    private var destroyed = false
    private var activityNotifications: ActivityNotifications? = null
    private var lastConnected: List<String>? = null
    private var ringer: Ringer? = null
    private var pcNotifications: PcNotifications? = null
    private var bluetoothLink: BluetoothLink? = null

    override fun onCreate() {
        super.onCreate()
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, getString(R.string.phone_channel_connections), NotificationManager.IMPORTANCE_LOW))
        manager.createNotificationChannel(NotificationChannel(ALERT_CHANNEL, getString(R.string.phone_channel_items), NotificationManager.IMPORTANCE_DEFAULT))
        manager.createNotificationChannel(NotificationChannel(PAIRING_CHANNEL, getString(R.string.phone_channel_pairing), NotificationManager.IMPORTANCE_HIGH))
        pcNotifications = PcNotifications(this)
        ringer = Ringer(this) { peer -> scope.launch { ConnectionRepository.stopAction(peer, "ring") } }
        activityNotifications = ActivityNotifications(this) { media, action, position ->
            scope.launch { ConnectionRepository.command("mediaCommand", "peerId" to media.peerId, "sessionId" to media.status.sessionId,
                "command" to action, "positionMs" to position.toString()) }
        }
        ServiceCompat.startForeground(this, 1, notification(), if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            STOP_QUEUE -> { ConnectionRepository.cancelFileQueue(); return START_NOT_STICKY }
            RING_DEVICE -> {
                intent.getStringExtra("peerId")?.let { peer -> scope.launch { ConnectionRepository.requestAction(peer, "ring", true) } }
                return START_NOT_STICKY
            }
            STOP_RING -> {
                intent.getStringExtra("peerId")?.let { peer -> scope.launch { ConnectionRepository.stopAction(peer, "ring") } }
                return START_NOT_STICKY
            }
            CANCEL_TRANSFER -> { intent.getStringExtra("transferId")?.let { id -> scope.launch { ConnectionRepository.command("cancelTransfer", "transferId" to id) } }; return START_NOT_STICKY }
            ANSWER_OFFER -> {
                val offer = intent.getStringExtra("offerId").orEmpty()
                val accept = intent.getBooleanExtra("accept", false)
                scope.launch { ConnectionRepository.command("answerFileOffer", "offerId" to offer, "accept" to accept.toString()) }
                getSystemService(NotificationManager::class.java).cancel(offer.hashCode())
                return START_NOT_STICKY
            }
            COPY_TEXT -> {
                val text = ConnectionRepository.state.value.snapshot.messages.find { it.id == intent.getStringExtra("messageId") }?.text
                if (text != null) getSystemService(android.content.ClipboardManager::class.java).setPrimaryClip(android.content.ClipData.newPlainText(getString(R.string.app_name), text))
                return START_NOT_STICKY
            }
            // A PC's notification swiped away here, or "Don't show" for its app.
            DISMISS_PC_NOTE, MUTE_PC_APP -> {
                val peer = intent.getStringExtra("peerId").orEmpty()
                val dismiss = intent.action == DISMISS_PC_NOTE
                val value = intent.getStringExtra(if (dismiss) "key" else "app").orEmpty()
                scope.launch {
                    ConnectionRepository.channelSend(peer, "notifications", if (dismiss) "dismiss" else "mute", kotlinx.serialization.json.buildJsonObject { put(if (dismiss) "key" else "app", kotlinx.serialization.json.JsonPrimitive(value)) }) // not interface text
                }
                return START_NOT_STICKY
            }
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
                        statusObserver?.close()
                        statusObserver = null
                        phoneShare?.close()
                        phoneShare = null
                        bluetoothLink?.close()
                        bluetoothLink = null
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
                            statusObserver = StatusObserver(applicationContext, scope, owner).also { it.start() }
                            phoneShare = PhoneShare(applicationContext, scope).also { it.start() }
                            bluetoothLink = BluetoothLink(applicationContext, scope).also { it.start() }
                        }
                    }
                    lastMessageId = ConnectionRepository.state.value.snapshot.received.lastOrNull()?.id
                    // Engine changes are pushed; nothing here polls.
                    launch { ConnectionRepository.pumpEvents() }
                    watchNetwork()
                    ConnectionRepository.state.map { it.snapshot to it.sendQueue }.distinctUntilChanged().collect { (snapshot, _) ->
                        ringer?.update(snapshot)
                        pcNotifications?.update(snapshot)
                        val pairing = snapshot.pairingRequests.firstOrNull()
                        if (pairing != null && pairing.id != lastPairingId) {
                            notifyAlert(2, getString(R.string.notify_pairing, pairing.peerName), getString(R.string.phone_review_code), action = getString(R.string.action_review), channel = PAIRING_CHANNEL)
                            lastPairingId = pairing.id
                        }
                        if (pairing == null && lastPairingId != null) {
                            getSystemService(NotificationManager::class.java).cancel(2)
                            lastPairingId = null
                        }
                        val message = snapshot.received.lastOrNull { it.kind !in listOf("clipboard", "clipboardSync") }
                        if (message != null && message.id != lastMessageId) {
                            val sender = snapshot.peers.find { it.id == message.peerId }?.name ?: getString(R.string.device_fallback_name)
                            val link = message.kind == "link"
                            // The lock screen shows who sent it, never the content.
                            notifyAlert(3, if (link) getString(R.string.notify_link, sender, "").trimEnd(':', ' ') else sender, message.text.take(200), private = true,
                                extra = if (link) linkAction(message) else copyAction(message))
                            lastMessageId = message.id
                        }
                        DeviceShortcuts.publish(applicationContext, snapshot.peers)
                        // The low-battery automation, once per drop.
                        snapshot.peers.forEach { peer ->
                            lowBatteryNow(lastPeers[peer.id], peer)?.let { level ->
                                notifyAlert(("battery" + peer.id).hashCode(), getString(R.string.notify_low_battery, peer.name, level.toString()), "", open = openApp(peer.id))
                            }
                        }
                        lastPeers = snapshot.peers.associateBy { it.id }
                        snapshot.fileOffers.filter { it.id !in offered }.forEach { offer ->
                            val sender = snapshot.peers.find { it.id == offer.peerId }?.name ?: getString(R.string.device_fallback_name)
                            val title = offer.guestName?.let { getString(R.string.offer_guest_title, it, offer.fileName) } ?: getString(R.string.notify_offer, sender, offer.fileName)
                            notifyAlert(offer.id.hashCode(), title, getString(R.string.offer_size, formatBytes(offer.size)), private = true,
                                channel = PAIRING_CHANNEL, extra = listOf(
                                    NotificationCompat.Action(0, getString(R.string.offer_accept), answer(offer, true)),
                                    NotificationCompat.Action(0, getString(R.string.offer_decline), answer(offer, false)),
                                ))
                        }
                        (offered - snapshot.fileOffers.map { it.id }.toSet()).forEach { getSystemService(NotificationManager::class.java).cancel(it.hashCode()) }
                        offered.clear(); offered.addAll(snapshot.fileOffers.map { it.id })
                        val connected = snapshot.peers.filter { it.paired && it.online }.map { it.name }
                        if (connected != lastConnected) {
                            lastConnected = connected
                            getSystemService(NotificationManager::class.java).notify(1, notification())
                        }
                        withContext(Dispatchers.Main.immediate) {
                            ClipboardSync.receive(applicationContext, snapshot)
                            DeviceWidget.update(applicationContext, ConnectionRepository.state.value)
                            activityNotifications?.update(ConnectionRepository.state.value, notification())?.let { updated ->
                                getSystemService(NotificationManager::class.java).notify(1, updated)
                            }
                        }
                        val received = snapshot.transfers.filter { it.direction == "receive" && it.status == "complete" }
                        received.filter { it.id !in completedFiles }.forEach { file ->
                            val sender = snapshot.peers.find { it.id == file.peerId }?.name ?: getString(R.string.device_fallback_name)
                            // Saved to Downloads/OneConnect unless the person keeps received files private.
                            // A folder's files are saved one by one; the folder itself only notifies.
                            val keep = ReceivedFiles.keepPrivate(applicationContext)
                            val saved = !keep && (file.isFolder || ReceivedFiles.saveToDownloads(applicationContext, snapshot, file) != null)
                            if (!file.inFolder) notifyFile(file, snapshot, getString(R.string.notify_file, file.fileName, sender),
                                getString(if (saved) R.string.phone_notify_file_body else R.string.phone_notify_file_private))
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
        val open = openApp()
        val stop = PendingIntent.getService(this, 1, Intent(this, ConnectionService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        val connected = lastConnected.orEmpty()
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(when (connected.size) {
                0 -> getString(R.string.phone_waiting_for_devices)
                1 -> getString(R.string.phone_connected_to, connected[0])
                else -> resources.getQuantityString(R.plurals.phone_connected_to_many, connected.size, connected.size)
            })
            .setContentText(if (connected.isEmpty()) getString(R.string.phone_nearby_can_find) else connected.joinToString(", "))
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, getString(R.string.action_pause), stop)
            .build()
    }

    private fun notifyAlert(id: Int, title: String, body: String, private: Boolean = false, action: String? = null,
        channel: String = ALERT_CHANNEL, open: PendingIntent = openApp(), extra: List<NotificationCompat.Action> = emptyList()) {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        runCatching {
            val builder = NotificationCompat.Builder(this, channel)
                .setSmallIcon(R.drawable.ic_notification).setContentTitle(title).setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body)).setContentIntent(open).setAutoCancel(true)
            if (private) builder.setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setPublicVersion(NotificationCompat.Builder(this, channel).setSmallIcon(R.drawable.ic_notification).setContentTitle(getString(R.string.app_name)).setContentText(getString(R.string.phone_new_item)).build())
            if (action != null) builder.addAction(0, action, open)
            extra.forEach(builder::addAction)
            getSystemService(NotificationManager::class.java).notify(id, builder.build())
        }
    }

    private fun openApp(device: String? = null): PendingIntent {
        val intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        device?.let { intent.putExtra(MainActivity.EXTRA_DEVICE, it) }
        return PendingIntent.getActivity(this, device?.hashCode() ?: 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    /** "report.pdf from PC" with Open and Share; tapping it opens the file. */
    private fun notifyFile(file: Transfer, snapshot: Snapshot, title: String, body: String) {
        val code = file.id.hashCode()
        val open = runCatching { PendingIntent.getActivity(this, code, ReceivedFiles.openIntent(this, snapshot, file), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT) }.getOrNull()
        val share = runCatching { PendingIntent.getActivity(this, code + 1, ReceivedFiles.shareIntent(this, snapshot, file, getString(R.string.action_share)), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT) }.getOrNull()
        notifyAlert(4, title, body, private = true, open = open ?: openApp(file.peerId), extra = listOfNotNull(
            open?.let { NotificationCompat.Action(0, getString(R.string.action_open), it) },
            share?.let { NotificationCompat.Action(0, getString(R.string.action_share), it) },
        ))
    }

    private fun answer(offer: FileOffer, accept: Boolean): PendingIntent = PendingIntent.getService(this, offer.id.hashCode() + if (accept) 1 else 2,
        Intent(this, ConnectionService::class.java).setAction(ANSWER_OFFER).putExtra("offerId", offer.id).putExtra("accept", accept),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun copyAction(message: ReceivedMessage) = listOf(NotificationCompat.Action(0, getString(R.string.action_copy),
        PendingIntent.getService(this, message.id.hashCode(), Intent(this, ConnectionService::class.java).setAction(COPY_TEXT).putExtra("messageId", message.id), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)))
    /** Only web links open, and only after the person taps Open. */
    private fun linkAction(message: ReceivedMessage): List<NotificationCompat.Action> {
        if (!isLink(message.text)) return copyAction(message)
        val view = Intent(Intent.ACTION_VIEW, android.net.Uri.parse(message.text.trim())).addCategory(Intent.CATEGORY_BROWSABLE)
        return listOf(NotificationCompat.Action(0, getString(R.string.action_open), PendingIntent.getActivity(this, message.id.hashCode(), view, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))) + copyAction(message)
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
        pcNotifications?.close()
        bluetoothLink?.close()
        networkCallback?.let { callback -> runCatching { getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(callback) } }
        networkCallback = null
        activityNotifications?.close()
        ringer?.close()
        activityNotifications = null
        batteryObserver?.close()
        batteryObserver = null
        statusObserver?.close()
        statusObserver = null
        phoneShare?.close()
        phoneShare = null
        DeviceWidget.update(applicationContext, AppState(snapshot = ConnectionRepository.state.value.snapshot))
        multicast?.let { if (it.isHeld) it.release() }
        scope.cancel()
        // Android may destroy a foreground service; release native sockets and runtime too.
        CoroutineScope(Dispatchers.IO).launch { ConnectionRepository.stop(owner) }
        super.onDestroy()
    }
    override fun onBind(intent: Intent?): IBinder? = null
    companion object {
        const val STOP_QUEUE = "app.oneconnect.android.STOP_QUEUE"
        const val STOP_RING = "app.oneconnect.android.STOP_RING"
        const val RING_DEVICE = "app.oneconnect.android.RING_DEVICE"
        const val CANCEL_TRANSFER = "app.oneconnect.android.CANCEL_TRANSFER"
        const val MEDIA_ACTION = "app.oneconnect.android.MEDIA_ACTION"
        const val STOP = "app.oneconnect.android.STOP"
        const val COPY_TEXT = "app.oneconnect.android.COPY_TEXT"
        const val ANSWER_OFFER = "app.oneconnect.android.ANSWER_OFFER"
        const val DISMISS_PC_NOTE = "app.oneconnect.android.DISMISS_PC_NOTE"
        const val MUTE_PC_APP = "app.oneconnect.android.MUTE_PC_APP"
        private const val CHANNEL = "connections"
        private const val ALERT_CHANNEL = "shared-items"
        private const val PAIRING_CHANNEL = "pairing-requests"
    }
}
