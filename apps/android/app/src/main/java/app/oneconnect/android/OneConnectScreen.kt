@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.*
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable fun OneConnectScreen(
    state: AppState,
    theme: ThemeChoice = ThemeChoice.SYSTEM,
    motion: Boolean,
    pendingShare: PendingShare? = null,
    onCommand: (String, List<Pair<String, String>>) -> Unit,
    onSendText: (String, String) -> Unit,
    onGroup: GroupAction = { _, _ -> },
    onPickFile: (String) -> Unit,
    onClipboard: () -> String,
    onCopy: (String) -> Unit,
    onReceivedFile: (Transfer) -> Unit,
    onSaveReceivedFile: (Transfer) -> Unit,
    onRename: (String) -> Unit,
    onRunningChange: (Boolean) -> Unit,
    onNotifications: () -> Unit,
    onThemeChange: (ThemeChoice) -> Unit,
    onMotionChange: (Boolean) -> Unit,
    onShareTo: (String) -> Unit,
    onDiscardShare: () -> Unit,
    onClearMessage: () -> Unit,
    onCancelFileQueue: () -> Unit = {},
    onSelectPairingRequest: (String) -> Unit = {},
    onDismissConnectionFlow: () -> Unit = {},
    onScanCode: (String) -> Unit = {},
    onSendClipboard: (String, String) -> Unit = { _, _ -> },
    onPublishFiles: (Boolean) -> Unit = {},
    onPickPhotos: (String) -> Unit = {},
    notificationOptions: NotificationOptions = NotificationOptions(),
    onNotificationOptions: (NotificationOptions) -> Unit = {},
    onOpenReceived: (Transfer) -> Unit = onReceivedFile,
    onOpenLink: (ReceivedMessage) -> Unit = {},
    savedToDownloads: (Transfer) -> Boolean = { false },
    keepPrivate: Boolean = false,
    onKeepPrivate: (Boolean) -> Unit = {},
    initialDevice: String? = null,
    /** Null when Android doesn't ask for local network access. */
    localNetwork: Boolean? = null,
    onFixLocalNetwork: () -> Unit = {},
    openAddDevice: Boolean = false,
) {
    // Every action from the screens passes here: one place for its haptic.
    val view = androidx.compose.ui.platform.LocalView.current
    DisposableEffect(view) { Haptics.attach(view); onDispose { Haptics.detach(view) } }
    val baseCommand = onCommand
    val onCommand: (String, List<Pair<String, String>>) -> Unit = { action, fields -> Haptics.forCommand(action, fields)?.let(Haptics::play); baseCommand(action, fields) }
    val baseSendText = onSendText
    val onSendText: (String, String) -> Unit = { peer, text -> Haptics.play(Haptics.Kind.CONFIRM); baseSendText(peer, text) }
    val baseClipboard = onSendClipboard
    val onSendClipboard: (String, String) -> Unit = { peer, text -> Haptics.play(Haptics.Kind.CONFIRM); baseClipboard(peer, text) }
    val baseGroup = onGroup
    val onGroup: GroupAction = { action, fields ->
        Haptics.play(when (action) { "sendTextToGroup", "createGroup" -> Haptics.Kind.CONFIRM; "deleteGroup" -> Haptics.Kind.REJECT; else -> Haptics.Kind.TAP })
        baseGroup(action, fields)
    }
    var destination by rememberSaveable { mutableStateOf(Destination.DEVICES) }
    var selectedId by rememberSaveable { mutableStateOf(initialDevice) }
    var addDevice by remember { mutableStateOf(openAddDevice) }
    var scanCode by remember { mutableStateOf(false) }
    var showCode by remember { mutableStateOf(false) }
    val selectedPeer = state.snapshot.peers.find { it.id == selectedId }
    LaunchedEffect(initialDevice) { if (initialDevice != null) { selectedId = initialDevice; destination = Destination.DEVICES } }
    LaunchedEffect(openAddDevice) { if (openAddDevice) addDevice = true }
    // A forgotten device or deleted group closes; a group's selection is kept while the group exists.
    val selectedGroup = state.snapshot.groups.any { groupSelection(it.id) == selectedId }
    LaunchedEffect(selectedId, state.snapshot.peers.map { it.id }, state.snapshot.groups.map { it.id }) { if (selectedId != null && selectedPeer == null && !selectedGroup) selectedId = null }
    var rename by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val snapshot = state.snapshot
    val context = LocalContext.current
    // When each device's Activity was last on screen, kept on this phone only.
    val viewedPrefs = remember { context.getSharedPreferences("activity_viewed", android.content.Context.MODE_PRIVATE) }
    var viewed by remember { mutableStateOf(viewedPrefs.all.mapNotNull { (key, value) -> (value as? Long)?.let { key to it } }.toMap()) }
    val unreadCount = { id: String -> snapshot.activity(id).count { it.incoming && it.at > (viewed[id] ?: 0) && it.at < Long.MAX_VALUE / 2 } }
    val openId = selectedId.takeIf { destination == Destination.DEVICES }
    LaunchedEffect(openId, snapshot.messages.size, snapshot.transfers.size) {
        val id = openId ?: return@LaunchedEffect
        val latest = snapshot.activity(id).filter { it.at < Long.MAX_VALUE / 2 }.maxOfOrNull { it.at } ?: return@LaunchedEffect
        if (latest > (viewed[id] ?: 0)) { viewed = viewed + (id to latest); viewedPrefs.edit().putLong(id, latest).apply() }
    }
    LaunchedEffect(state.running) { if (!state.running) { scanCode = false; addDevice = false } }
    val message = (state.error ?: state.notice)?.text()
    // Something that failed buzzes like a refusal; the action itself already confirmed or tapped.
    LaunchedEffect(state.error) { if (state.error != null) Haptics.play(Haptics.Kind.REJECT) }
    LaunchedEffect(message) {
        message?.let { snackbar.showSnackbar(it); onClearMessage() }
    }
    val activity = remember(onCommand, onCopy, onOpenReceived, onReceivedFile, onOpenLink) {
        object : ActivityActions {
            override fun cancel(transfer: Transfer) = onCommand("cancelTransfer", listOf("transferId" to transfer.id))
            override fun open(transfer: Transfer) = onOpenReceived(transfer)
            override fun share(transfer: Transfer) = onReceivedFile(transfer)
            override fun copy(message: ReceivedMessage) {
                onCopy(message.text)
                if (message.direction != "send") onCommand("markOpened", listOf("messageId" to message.id))
            }
            override fun openLink(message: ReceivedMessage) {
                onOpenLink(message)
                if (message.direction != "send") onCommand("markOpened", listOf("messageId" to message.id))
            }
        }
    }
    val clipboardEmpty = stringResource(R.string.clipboard_empty)
    val device = DeviceCallbacks(
        command = onCommand,
        sendText = { peer, text, kind -> if (kind == "text") onSendText(peer, text) else onCommand("sendText", listOf("peerId" to peer, "text" to text, "kind" to kind)) },
        pickFiles = onPickFile,
        // One tap: read this phone's clipboard and send it.
        sendClipboard = { peer -> onClipboard().takeIf { shareableText(it) }?.let { onSendClipboard(peer.id, it) } ?: context.toast(clipboardEmpty) },
        paste = onClipboard,
        cancelQueue = onCancelFileQueue,
        publish = onPublishFiles,
        activity = activity,
        savedToDownloads = savedToDownloads,
    )
    AppNavigation(
        state = state, motion = motion, snackbar = snackbar,
        destination = destination, onDestination = { destination = it },
        selectedId = selectedId, onSelect = { selectedId = it },
        navigation = NavigationCallbacks(unread = { id -> unreadCount(id) }, onAdd = { addDevice = true }, onRename = { rename = true }, onRunningChange = onRunningChange, onSelectPairingRequest = onSelectPairingRequest),
        device = device,
        onGroup = onGroup,
    ) {
        SettingsPage(snapshot, state.running, theme, motion, { rename = true }, onRunningChange, onNotifications, onThemeChange, onMotionChange, notificationOptions, onNotificationOptions, onCopy, keepPrivate, onKeepPrivate, onCommand, localNetwork, onFixLocalNetwork) { selectedId = it; destination = Destination.DEVICES }
    }

    if (showCode && state.running) ShowCodeDialog(state, onDismiss = { showCode = false }) { request -> showCode = false; onSelectPairingRequest(request) }
    // A Bluetooth connection from Add device: its new pairing request opens the code check by itself.
    var bluetoothAttempt by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(state.snapshot.pairingRequests, bluetoothAttempt, state.running, addDevice) {
        val attempt = bluetoothAttempt ?: return@LaunchedEffect
        if (!state.running || addDevice) { bluetoothAttempt = null; return@LaunchedEffect }
        BluetoothLink.matchRequest(state.snapshot.pairingRequests, attempt)?.let {
            bluetoothAttempt = null
            onSelectPairingRequest(it.id)
        }
    }
    if (addDevice) AddDeviceSheet(state, onDismiss = { addDevice = false }, onScan = { addDevice = false; scanCode = true }, onShowCode = { addDevice = false; showCode = true },
        onBluetoothConnected = { bluetoothAttempt = it; addDevice = false }) { address ->
        addDevice = false
        onCommand("connect", listOf("address" to address))
    }
    if (scanCode && state.running) ScanCodeDialog(
        onDismiss = { scanCode = false },
        onUseAddress = { scanCode = false; addDevice = true },
        onCode = { payload -> scanCode = false; onScanCode(payload) },
    )
    // Another device is ringing this phone: Stop is one tap here, in the notification, or on that device.
    snapshot.actions.firstOrNull { it.incoming && it.kind == "ring" }?.let { ring ->
        val name = snapshot.peers.find { it.id == ring.peerId }?.name ?: stringResource(R.string.device_fallback_name)
        AlertDialog(onDismissRequest = { }, icon = { Icon(Icons.Outlined.NotificationsActive, null, tint = MaterialTheme.colorScheme.primary) },
            title = { Text(stringResource(R.string.phone_ringing, name)) },
            text = { Text(stringResource(R.string.notify_ringing_body, name)) },
            confirmButton = { Button(onClick = { onCommand("stopAction", listOf("peerId" to ring.peerId, "kind" to "ring")) }) { Text(stringResource(R.string.action_stop)) } })
    }
    state.pairingRequestToDisplay()?.let { request ->
        // A scanned code already proved both devices; ask once, by name, on the device that showed it.
        if (request.fromCode) AlertDialog(
            onDismissRequest = { }, icon = { Icon(Icons.Outlined.VerifiedUser, null, tint = MaterialTheme.colorScheme.primary) },
            title = {
                val peer = snapshot.peers.find { it.id == request.peerId }
                Text(if (request.approvedLocally) stringResource(R.string.pairing_waiting, request.peerName)
                    else stringResource(R.string.pairing_add_title, request.peerName, deviceTypeLabel(peer?.deviceType, peer?.platform).text()))
            },
            text = { Text(stringResource(if (request.approvedLocally) R.string.pairing_add_waiting_help else R.string.pairing_scanned_help, request.peerName)) },
            confirmButton = {
                if (request.approvedLocally) TextButton(enabled = !state.busy, onClick = { onCommand("rejectPairing", listOf("requestId" to request.id)) }) { Text(stringResource(R.string.action_cancel)) }
                else Button(enabled = !state.busy, onClick = { onCommand("approvePairing", listOf("requestId" to request.id)) }) { Text(stringResource(R.string.action_add)) }
            },
            dismissButton = if (request.approvedLocally) null else {
                { TextButton(enabled = !state.busy, onClick = { onCommand("rejectPairing", listOf("requestId" to request.id)) }) { Text(stringResource(R.string.action_not_now)) } }
            },
        ) else AlertDialog(
            onDismissRequest = { }, icon = { Icon(Icons.Outlined.VerifiedUser, null, tint = MaterialTheme.colorScheme.primary) },
            title = { Text(stringResource(R.string.pairing_check_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
                    Text(stringResource(R.string.pairing_check_subtitle, request.peerName))
                    val codeLabel = stringResource(R.string.pairing_code_label, request.verificationCode)
                    Text(request.verificationCode, fontSize = 30.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.5.sp, color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.semantics { contentDescription = codeLabel })
                    if (request.approvedLocally) Text(stringResource(R.string.pairing_waiting, request.peerName), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else Text(stringResource(R.string.pairing_only_if_match), style = MaterialTheme.typography.bodyMedium)
                }
            },
            confirmButton = { Button(enabled = !request.approvedLocally && !state.busy, onClick = { onCommand("approvePairing", listOf("requestId" to request.id)) }) { Text(stringResource(R.string.action_codes_match)) } },
            dismissButton = { TextButton(enabled = !state.busy, onClick = { onCommand("rejectPairing", listOf("requestId" to request.id)) }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
    /** After adding a device: one step to choose what it can do, then open it. */
    val applySetup = { peer: Peer, choices: Map<String, Boolean>, mine: Boolean ->
        choices.forEach { (feature, wanted) ->
            // Someone else's device asks before each file (plan §12.1).
            val value = when { !wanted -> "block"; feature == "files" && !mine -> "ask"; else -> "allow" }
            val current = when { !peer.permissions.allows(feature) -> "block"; feature == "files" && peer.permissions.askFiles -> "ask"; else -> "allow" }
            if (current != value) onCommand("setPermission", listOf("peerId" to peer.id, "permission" to feature, "value" to value))
        }
        // "It's mine" also puts it in My devices, to send to all of them at once.
        if (mine) onGroup("addToMyDevices", mapOf("peerId" to kotlinx.serialization.json.JsonPrimitive(peer.id)))
        onDismissConnectionFlow()
        selectedId = peer.id
        destination = Destination.DEVICES
    }
    state.outgoingConnection?.let { outgoing ->
        when (outgoing.phase) {
            ConnectionPhase.CONNECTING -> AlertDialog(onDismissRequest = { },
                title = { Text(stringResource(R.string.phone_connecting)) },
                text = { Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    if (motion) CircularProgressIndicator(Modifier.size(28.dp))
                    Text(if (outgoing.fromScan) stringResource(R.string.phone_confirming_scan) else stringResource(R.string.phone_waiting_at, outgoing.address))
                } },
                confirmButton = { TextButton(onClick = onDismissConnectionFlow) { Text(stringResource(R.string.phone_close)) } })
            ConnectionPhase.ENDED -> AlertDialog(onDismissRequest = onDismissConnectionFlow,
                title = { Text(stringResource(R.string.phone_could_not_connect)) },
                text = { Text(outgoing.failure?.text() ?: stringResource(R.string.pairing_ended_help, outgoing.peerName ?: stringResource(R.string.pairing_it))) },
                confirmButton = { Button(enabled = state.running && !state.busy, onClick = {
                    if (outgoing.fromScan) { onDismissConnectionFlow(); scanCode = true }
                    else onCommand("connect", listOf("address" to outgoing.address))
                }) { Text(stringResource(if (outgoing.fromScan) R.string.phone_scan_again else R.string.action_try_again)) } },
                dismissButton = { TextButton(onClick = onDismissConnectionFlow) { Text(stringResource(R.string.phone_close)) } })
            ConnectionPhase.CONNECTED -> {
                val peer = snapshot.peers.find { it.id == outgoing.receipt?.peerId && it.paired }
                if (peer != null) ShareSetupDialog(peer) { choices, mine -> applySetup(peer, choices, mine) }
                else AlertDialog(onDismissRequest = onDismissConnectionFlow, title = { Text(stringResource(R.string.phone_connected, outgoing.peerName ?: stringResource(R.string.pairing_your_device))) },
                    confirmButton = { Button(onClick = onDismissConnectionFlow) { Text(stringResource(R.string.action_done)) } })
            }
            ConnectionPhase.WAITING -> Unit
        }
    }
    if (state.outgoingConnection == null && state.incomingPairing != null && state.pairingRequestToDisplay() == null) {
        val selected = state.incomingPairing
        val peer = snapshot.peers.find { it.id == selected.peerId && it.paired && it.online }
        if (peer != null) ShareSetupDialog(peer) { choices, mine -> applySetup(peer, choices, mine) }
        else AlertDialog(onDismissRequest = onDismissConnectionFlow,
            title = { Text(stringResource(R.string.pairing_ended, selected.peerName)) },
            text = { Text(stringResource(R.string.pairing_ended_help, selected.peerName)) },
            confirmButton = { TextButton(onClick = onDismissConnectionFlow) { Text(stringResource(R.string.phone_close)) } })
    }
    // Ask before receiving: one offer at a time, oldest first.
    snapshot.fileOffers.firstOrNull()?.takeIf { state.running }?.let { offer ->
        val from = snapshot.peers.find { it.id == offer.peerId }?.name ?: stringResource(R.string.device_fallback_name)
        AlertDialog(onDismissRequest = { },
            text = {
                key(offer.id) {
                    Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text(offer.guestName?.let { stringResource(R.string.offer_guest_title, it, offer.fileName) }
                            ?: stringResource(R.string.offer_title, from, offer.fileName),
                            style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface)
                        offer.files?.let { Text(pluralStringResource(R.plurals.offer_folder, it, it)) }
                        Text(stringResource(R.string.offer_size, formatBytes(offer.size)))
                    }
                }
            },
            confirmButton = { Button(onClick = { onCommand("answerFileOffer", listOf("offerId" to offer.id, "accept" to "true")) }) { Text(stringResource(R.string.offer_accept)) } },
            dismissButton = { TextButton(onClick = { onCommand("answerFileOffer", listOf("offerId" to offer.id, "accept" to "false")) }) { Text(stringResource(R.string.offer_decline)) } })
    }
    if (rename) {
        var name by remember { mutableStateOf(snapshot.localDevice.name) }
        val valid = validDeviceName(name)
        AlertDialog(onDismissRequest = { rename = false }, title = { Text(stringResource(R.string.phone_rename_title)) },
            text = { OutlinedTextField(name, { name = it }, label = { Text(stringResource(R.string.local_name_field)) }, singleLine = true, isError = valid == null,
                supportingText = { Text(if (valid == null) stringResource(R.string.settings_name_rule, MAX_NAME_CHARACTERS) else stringResource(R.string.phone_rename_preview, valid)) }) },
            confirmButton = { Button(enabled = valid != null && state.running, onClick = { rename = false; onRename(valid!!) }) { Text(stringResource(R.string.action_save)) } },
            dismissButton = { TextButton(onClick = { rename = false }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
    if (pendingShare != null) {
        AlertDialog(onDismissRequest = onDiscardShare, title = { Text(stringResource(R.string.phone_share_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(if (pendingShare.files.isNotEmpty()) pluralStringResource(R.plurals.phone_share_files, pendingShare.files.size, pendingShare.files.size) else stringResource(R.string.phone_share_text))
                    val peers = snapshot.peers.filter { it.paired }
                    if (peers.isEmpty()) Text(stringResource(R.string.pick_none), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (!state.running) Text(stringResource(R.string.phone_service_paused), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (pendingShare.files.isNotEmpty()) Text(stringResource(R.string.phone_queue_note), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (pendingShare.files.isNotEmpty() && state.sendQueue.active) Text(stringResource(R.string.phone_finish_queue), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    // Offline devices stay listed, with the reason, instead of vanishing.
                    peers.forEach { peer ->
                        Button(onClick = { onShareTo(peer.id) }, modifier = Modifier.fillMaxWidth(), enabled = state.running && (pendingShare.files.isEmpty() || !state.sendQueue.active)) {
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                Text(peer.name)
                                if (!peer.online) Text(stringResource(R.string.phone_send_later), style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                }
            }, confirmButton = { TextButton(onClick = onDiscardShare) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
}

private fun android.content.Context.toast(text: String) = android.widget.Toast.makeText(this, text, android.widget.Toast.LENGTH_SHORT).show()

@Composable internal fun deviceIcon(peer: Peer): ImageVector = when (peer.deviceType.takeIf { it != "unknown" } ?: if (peer.platform.lowercase() == "android") "phone" else "desktop") {
    "phone" -> Icons.Outlined.Smartphone
    "tablet" -> Icons.Outlined.TabletAndroid
    "laptop" -> Icons.Outlined.Laptop
    "tv" -> Icons.Outlined.Tv
    else -> Icons.Outlined.DesktopWindows
}

@Composable internal fun BatteryBadge(battery: RemoteBattery, motion: Boolean) {
    val colors = MaterialTheme.colorScheme
    val tint = if (battery.level <= 15 && !battery.charging) colors.error else colors.primary
    val progress by animateFloatAsState(battery.level / 100f,
        animationSpec = if (motion) tween(350, easing = FastOutSlowInEasing) else snap(), label = "battery level")
    val status = stringResource(R.string.phone_battery_status, stringResource(if (battery.charging) R.string.battery_charging else if (battery.level == 100) R.string.battery_full else R.string.phone_battery), battery.level)
    Surface(color = tint.copy(alpha = .08f), shape = RoundedCornerShape(12.dp),
        modifier = Modifier.semantics(mergeDescendants = true) { contentDescription = status }) {
        Row(Modifier.padding(horizontal = 10.dp, vertical = 7.dp), horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(if (battery.charging) Icons.Outlined.BatteryChargingFull else Icons.Outlined.BatteryFull, null, tint = tint, modifier = Modifier.size(17.dp))
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(stringResource(if (battery.charging) R.string.phone_battery_charging else if (battery.level == 100) R.string.phone_battery_full else R.string.battery_percent, battery.level), color = tint, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                LinearProgressIndicator(progress = { progress }, modifier = Modifier.width(72.dp).height(3.dp), color = tint,
                    trackColor = tint.copy(alpha = .15f), drawStopIndicator = {})
            }
        }
    }
}

@Composable private fun SettingsPage(snapshot: Snapshot, running: Boolean, theme: ThemeChoice, motion: Boolean, onRename: () -> Unit, onRunningChange: (Boolean) -> Unit, onNotifications: () -> Unit, onThemeChange: (ThemeChoice) -> Unit, onMotionChange: (Boolean) -> Unit, options: NotificationOptions, onOptions: (NotificationOptions) -> Unit, onCopy: (String) -> Unit, keepPrivate: Boolean, onKeepPrivate: (Boolean) -> Unit, onCommand: (String, List<Pair<String, String>>) -> Unit,
    localNetwork: Boolean?, onFixLocalNetwork: () -> Unit, onOpenDevice: (String) -> Unit) {
    // Read again when the network changes, not on a timer.
    val context = LocalContext.current
    var networkChanges by remember { mutableIntStateOf(0) }
    DisposableEffect(Unit) {
        val connectivity = context.getSystemService(android.net.ConnectivityManager::class.java)
        val callback = object : android.net.ConnectivityManager.NetworkCallback() {
            override fun onLinkPropertiesChanged(network: android.net.Network, properties: android.net.LinkProperties) { networkChanges++ }
            override fun onLost(network: android.net.Network) { networkChanges++ }
        }
        val registered = runCatching { connectivity?.registerDefaultNetworkCallback(callback) }.isSuccess
        onDispose { if (registered) runCatching { connectivity?.unregisterNetworkCallback(callback) } }
    }
    val addresses by produceState<List<String>>(emptyList(), snapshot.localDevice.port, networkChanges) {
        value = withContext(Dispatchers.IO) {
            runCatching {
                java.net.NetworkInterface.getNetworkInterfaces().toList().filter { it.isUp && !it.isLoopback }
                    .flatMap { it.inetAddresses.toList() }.filterIsInstance<java.net.Inet4Address>()
                    .filterNot { it.isLoopbackAddress || it.isLinkLocalAddress }
                    .mapNotNull { it.hostAddress?.let { host -> "$host:${snapshot.localDevice.port}" } }.distinct()
            }.getOrDefault(emptyList())
        }
    }
    var sharedFolders by remember { mutableStateOf(PhoneFolders.folders(context)) }
    var bluetooth by remember { mutableStateOf(BluetoothLink.enabled(context)) }
    var dualLinks by remember { mutableStateOf(BluetoothLink.dualLinks(context)) }
    val askBluetooth = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) BluetoothLink.permissionGranted() else { BluetoothLink.setEnabled(context, false); bluetooth = false }
    }
    val pickFolder = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) { PhoneFolders.add(context, tree); sharedFolders = PhoneFolders.folders(context) }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { PageHeading(stringResource(R.string.nav_settings), stringResource(R.string.phone_preferences)) }
        item { Text(stringResource(R.string.local_this_phone), style = MaterialTheme.typography.titleLarge) }
        item { ActionTile(Icons.Outlined.Smartphone, snapshot.localDevice.name, stringResource(R.string.phone_rename), onClick = onRename) }
        // Guest sharing (guest.rs): ten minutes in which devices that aren't paired may offer files.
        item {
            val open = snapshot.guestUntil != null
            ActionTile(Icons.Outlined.Groups, stringResource(R.string.guest_title),
                if (open) stringResource(R.string.guest_stop) + " · " + stringResource(R.string.guest_help) else stringResource(R.string.guest_open) + " · " + stringResource(R.string.guest_help),
                enabled = running) { onCommand(if (open) "closeGuestWindow" else "openGuestWindow", emptyList()) }
        }
        // Bluetooth when there's no Wi-Fi (BluetoothLink); takes effect when connections next start.
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Icon(Icons.Outlined.Bluetooth, null, tint = MaterialTheme.colorScheme.primary)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.bluetooth_title), style = MaterialTheme.typography.titleMedium)
                        Text(stringResource(R.string.bluetooth_help), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(checked = bluetooth, onCheckedChange = { on ->
                        Haptics.toggle(on)
                        BluetoothLink.setEnabled(context, on); bluetooth = on
                        if (on && !BluetoothLink.allowed(context)) askBluetooth.launch(BluetoothLink.permission)
                    })
                }
            }
        }
        // Both links at once, so Bluetooth takes over the moment Wi-Fi drops.
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Icon(Icons.Outlined.SyncAlt, null, tint = MaterialTheme.colorScheme.primary)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.bluetooth_dual), style = MaterialTheme.typography.titleMedium)
                        Text(stringResource(R.string.bluetooth_dual_help), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(checked = bluetooth && dualLinks, enabled = bluetooth, onCheckedChange = { on ->
                        Haptics.toggle(on)
                        BluetoothLink.setDualLinks(context, on); dualLinks = on
                    })
                }
            }
        }
        // Folders this phone shares with devices allowed to browse its files (PhoneFolders).
        item { Text(stringResource(R.string.phone_folders_title), style = MaterialTheme.typography.titleLarge) }
        items(sharedFolders, key = { it.toString() }) { tree ->
            val name = remember(tree) { PhoneFolders.name(context, tree) }
            Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.Folder, null, tint = MaterialTheme.colorScheme.primary)
                Text(name, Modifier.padding(start = 12.dp).weight(1f))
                TextButton(onClick = { PhoneFolders.remove(context, tree); sharedFolders = PhoneFolders.folders(context) }) { Text(stringResource(R.string.phone_folders_remove, name)) }
            }
        }
        item { ActionTile(Icons.Outlined.CreateNewFolder, stringResource(R.string.phone_folders_add), stringResource(R.string.phone_folders_help)) { pickFolder.launch(null) } }
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Icon(Icons.Outlined.BatteryFull, null, tint = MaterialTheme.colorScheme.primary)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.phone_battery), style = MaterialTheme.typography.titleMedium)
                        Text(stringResource(R.string.phone_battery_help), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    val local = snapshot.localBattery?.takeIf { running && it.level in 0..100 }
                    if (local != null) BatteryBadge(RemoteBattery(local.level, local.charging), motion)
                    else Text(stringResource(R.string.phone_unavailable), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        if (localNetwork != null) item {
            Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface) {
                Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(R.string.phone_local_network), style = MaterialTheme.typography.titleMedium)
                        Text(stringResource(if (localNetwork) R.string.phone_local_network_allowed else R.string.phone_local_network_denied), style = MaterialTheme.typography.bodyMedium,
                            color = if (localNetwork) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error)
                    }
                    if (!localNetwork) Button(onClick = onFixLocalNetwork) { Text(stringResource(R.string.action_fix)) }
                }
            }
        }
        item { Text(stringResource(R.string.phone_received_files), style = MaterialTheme.typography.titleLarge) }
        item { SwitchTile(stringResource(R.string.phone_keep_private), stringResource(R.string.phone_keep_private_help), keepPrivate, onKeepPrivate) }
        item { Text(stringResource(R.string.settings_history), style = MaterialTheme.typography.titleLarge) }
        item { Text(stringResource(R.string.settings_history_help), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(0, 7, 30).forEach { days ->
                    FilterChip(selected = snapshot.historyRetentionDays == days, enabled = running, onClick = { onCommand("setHistoryRetention", listOf("days" to days.toString())) },
                        label = { Text(if (days == 0) stringResource(R.string.choice_until_restart) else pluralStringResource(R.plurals.choice_days, days, days)) })
                }
            }
        }
        item { OutlinedButton(onClick = { onCommand("clearHistory", emptyList()) }, enabled = running) { Text(stringResource(R.string.settings_clear_history)) } }
        item { Text(stringResource(R.string.settings_connections), style = MaterialTheme.typography.titleLarge) }
        item { SwitchTile(stringResource(R.string.phone_pause_connections), stringResource(R.string.phone_pause_help), !running) { onRunningChange(!it) } }
        item { Text(stringResource(R.string.settings_appearance), style = MaterialTheme.typography.titleLarge) }
        item {
            val themeLabel = stringResource(R.string.settings_theme)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.semantics { contentDescription = themeLabel }) {
                listOf(ThemeChoice.SYSTEM to stringResource(R.string.choice_match_system), ThemeChoice.LIGHT to stringResource(R.string.choice_light), ThemeChoice.DARK to stringResource(R.string.choice_dark)).forEach { (choice, label) ->
                    FilterChip(selected = theme == choice, onClick = { onThemeChange(choice) }, label = { Text(label) })
                }
            }
        }
        item { SwitchTile(stringResource(R.string.phone_animations), stringResource(R.string.phone_animations_help), motion, onMotionChange) }
        item { Text(stringResource(R.string.settings_notifications), style = MaterialTheme.typography.titleLarge) }
        item { SwitchTile(stringResource(R.string.phone_media_controls), stringResource(R.string.phone_media_controls_help), options.media) { onOptions(options.copy(media = it)) } }
        item { SwitchTile(stringResource(R.string.phone_transfer_progress), stringResource(R.string.phone_transfer_progress_help), options.transfers) { onOptions(options.copy(transfers = it)) } }
        item { SwitchTile(stringResource(R.string.phone_live_updates), stringResource(R.string.phone_live_updates_help), options.liveUpdates) { onOptions(options.copy(liveUpdates = it)) } }
        if (XiaomiIsland.supported) item { SwitchTile(stringResource(R.string.phone_xiaomi_island), stringResource(R.string.phone_xiaomi_island_help), options.xiaomiIsland) { onOptions(options.copy(xiaomiIsland = it)) } }
        item { SwitchTile(stringResource(R.string.phone_details), stringResource(R.string.phone_details_help), options.showDetails) { onOptions(options.copy(showDetails = it)) } }
        item { Text(stringResource(R.string.phone_media_device), style = MaterialTheme.typography.titleMedium) }
        item { FilterChip(selected = options.mediaPeerId.isBlank(), onClick = { onOptions(options.copy(mediaPeerId = "")) }, label = { Text(stringResource(R.string.phone_automatic)) }) }
        items(snapshot.peers.filter { it.paired }, key = { "media-choice-${it.id}" }) { peer ->
            FilterChip(selected = options.mediaPeerId == peer.id, onClick = { onOptions(options.copy(mediaPeerId = peer.id)) }, label = { Text(peer.name) })
        }
        item { ActionTile(Icons.Outlined.NotificationsNone, stringResource(R.string.phone_alerts), stringResource(R.string.phone_alerts_help), onClick = onNotifications) }
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.pairing_by_address), style = MaterialTheme.typography.titleMedium)
                    Text(stringResource(R.string.phone_addresses_help), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                    if (!running) Text(stringResource(R.string.phone_resume_addresses), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else if (addresses.isEmpty()) Text(stringResource(R.string.phone_network_hint), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else addresses.forEach { address ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(address, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                            IconButton(onClick = { onCopy(address) }) { Icon(Icons.Outlined.ContentCopy, stringResource(R.string.action_copy_named, address)) }
                        }
                    }
                }
            }
        }
        item { Text(stringResource(R.string.settings_privacy), style = MaterialTheme.typography.titleLarge) }
        item { Text(stringResource(R.string.settings_privacy_help), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        val paired = snapshot.peers.filter { it.paired }
        if (paired.isEmpty()) item { Text(stringResource(R.string.settings_privacy_empty), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        items(paired, key = { "access-${it.id}" }) { peer -> AccessRow(peer) { onOpenDevice(peer.id) } }
        item { Text(stringResource(R.string.help_connection_help), style = MaterialTheme.typography.titleLarge) }
        item { ConnectionChecks(snapshot, running, addresses, localNetwork, onFixLocalNetwork) }
        item { Text(stringResource(R.string.phone_version), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 14.dp)) }
    }
}

@Composable internal fun PageHeading(title: String, subtitle: String) {
    Column(Modifier.padding(top = 4.dp, bottom = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, style = MaterialTheme.typography.headlineMedium)
        Text(subtitle, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable internal fun EmptyCard(icon: ImageVector, title: String, description: String) {
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.fillMaxWidth().padding(24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(28.dp))
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(description, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable private fun ActionTile(icon: ImageVector, title: String, description: String, enabled: Boolean = true, onClick: () -> Unit) {
    Surface(onClick = { Haptics.play(Haptics.Kind.TAP); onClick() }, enabled = enabled, modifier = Modifier.alpha(if (enabled) 1f else .5f), shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = .5f)) {
        Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
            Column(Modifier.weight(1f).padding(start = 14.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(description, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 3.dp))
            }
            Icon(Icons.Outlined.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable private fun SwitchTile(title: String, description: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) { Text(title, style = MaterialTheme.typography.titleMedium); Text(description, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 3.dp)) }
            Switch(checked, { Haptics.toggle(it); onChange(it) })
        }
    }
}

@Composable internal fun DevicePermissionToggle(title: String, checked: Boolean, enabled: Boolean, motion: Boolean,
    checkedDescription: String = stringResource(R.string.phone_allowed), uncheckedDescription: String = stringResource(R.string.phone_blocked), onChange: (Boolean) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val thumbPosition by animateDpAsState(if (checked) 20.dp else 0.dp,
        animationSpec = if (motion) spring(dampingRatio = .85f, stiffness = Spring.StiffnessMediumLow) else snap(), label = "sharing thumb")
    val trackColor by animateColorAsState(if (checked) colors.primary else colors.surfaceVariant,
        animationSpec = if (motion) tween(180) else snap(), label = "sharing track")
    Surface(shape = RoundedCornerShape(22.dp), color = colors.surfaceVariant.copy(alpha = .5f)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(if (checked) checkedDescription else uncheckedDescription, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 3.dp))
            }
            Box(Modifier.size(52.dp, 48.dp).alpha(if (enabled) 1f else .4f)
                .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = { Haptics.toggle(it); onChange(it) })
                .semantics { contentDescription = title; stateDescription = if (checked) checkedDescription else uncheckedDescription }, contentAlignment = Alignment.Center) {
                Box(Modifier.size(52.dp, 32.dp).clip(CircleShape).background(trackColor).border(1.dp, if (checked) colors.primary else colors.outline, CircleShape).padding(4.dp)) {
                    Box(Modifier.offset(x = thumbPosition).size(24.dp).clip(CircleShape).background(if (checked) colors.onPrimary else colors.onSurfaceVariant), contentAlignment = Alignment.Center) {
                        if (checked) Icon(Icons.Outlined.Check, null, tint = colors.primary, modifier = Modifier.size(13.dp))
                    }
                }
            }
        }
    }
}


private val ACCESS = mapOf("files" to R.string.access_files, "text" to R.string.access_text, "battery" to R.string.access_battery, "clipboard" to R.string.access_clipboard, "media" to R.string.access_media, "library" to R.string.access_library,
    "ring" to R.string.access_ring, "lock" to R.string.access_lock, "awake" to R.string.access_awake, "open" to R.string.access_open, "status" to R.string.access_status,
    "notifications" to R.string.access_notifications, "photos" to R.string.access_photos, "input" to R.string.access_input, "commands" to R.string.access_commands)

/** One line per device: what it can do on this phone. */
@Composable private fun AccessRow(peer: Peer, onOpen: () -> Unit) {
    val allowed = FEATURES.filter { peer.permissions.allows(it) }.map { stringResource(ACCESS.getValue(it)) }
    Surface(onClick = onOpen, shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(deviceIcon(peer), null, tint = MaterialTheme.colorScheme.primary)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(peer.name, style = MaterialTheme.typography.titleMedium)
                Text(if (allowed.isEmpty()) stringResource(R.string.access_nothing, peer.name) else stringResource(R.string.access_summary, peer.name, allowed.joinToString(", ")),
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Icon(Icons.Outlined.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** Real checks with a plain explanation and, where Android allows, a fix. */
@Composable private fun ConnectionChecks(snapshot: Snapshot, running: Boolean, addresses: List<String>, localNetwork: Boolean?, onFixLocalNetwork: () -> Unit) {
    val context = LocalContext.current
    val unrestricted = remember { context.getSystemService(android.os.PowerManager::class.java)?.isIgnoringBatteryOptimizations(context.packageName) == true }
    @Composable fun Check(ok: Boolean, title: String, detail: String, fix: (() -> Unit)? = null) {
        Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.Top) {
            Icon(if (ok) Icons.Outlined.CheckCircle else Icons.Outlined.ErrorOutline, null, tint = if (ok) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error)
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (fix != null) TextButton(onClick = fix) { Text(stringResource(R.string.action_fix)) }
        }
    }
    Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            Check(running, stringResource(R.string.checks_service), stringResource(if (running) R.string.checks_service_ok else R.string.phone_service_paused))
            Check(addresses.isNotEmpty(), stringResource(R.string.checks_network),
                if (addresses.isNotEmpty()) stringResource(R.string.checks_network_ok, addresses.joinToString(", ")) else stringResource(R.string.checks_network_problem))
            Check(snapshot.discoveryRunning, stringResource(R.string.checks_discovery), stringResource(if (snapshot.discoveryRunning) R.string.checks_discovery_ok else R.string.checks_discovery_problem))
            if (localNetwork != null) Check(localNetwork, stringResource(R.string.phone_local_network),
                stringResource(if (localNetwork) R.string.phone_local_network_allowed else R.string.phone_local_network_denied), onFixLocalNetwork.takeIf { !localNetwork })
            Check(unrestricted, stringResource(R.string.phone_battery_optimised), stringResource(if (unrestricted) R.string.phone_battery_optimised_off else R.string.phone_battery_optimised_on),
                if (unrestricted) null else ({ runCatching { context.startActivity(android.content.Intent(android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) } }))
        }
    }
}
