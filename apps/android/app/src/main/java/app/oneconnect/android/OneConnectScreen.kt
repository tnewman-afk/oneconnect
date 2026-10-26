@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.*
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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
    openAddDevice: Boolean = false,
) {
    var destination by rememberSaveable { mutableStateOf(Destination.DEVICES) }
    var selectedId by rememberSaveable { mutableStateOf(initialDevice) }
    var addDevice by remember { mutableStateOf(openAddDevice) }
    var scanCode by remember { mutableStateOf(false) }
    val selectedPeer = state.snapshot.peers.find { it.id == selectedId }
    LaunchedEffect(initialDevice) { if (initialDevice != null) { selectedId = initialDevice; destination = Destination.DEVICES } }
    LaunchedEffect(openAddDevice) { if (openAddDevice) addDevice = true }
    LaunchedEffect(selectedId, state.snapshot.peers.map { it.id }) { if (selectedId != null && selectedPeer == null) selectedId = null }
    var rename by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val snapshot = state.snapshot
    val context = LocalContext.current
    LaunchedEffect(state.running) { if (!state.running) { scanCode = false; addDevice = false } }
    LaunchedEffect(state.error, state.notice) {
        (state.error ?: state.notice)?.let { snackbar.showSnackbar(it); onClearMessage() }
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
        navigation = NavigationCallbacks(onAdd = { addDevice = true }, onRename = { rename = true }, onRunningChange = onRunningChange, onSelectPairingRequest = onSelectPairingRequest),
        device = device,
    ) {
        SettingsPage(snapshot, state.running, theme, motion, { rename = true }, onRunningChange, onNotifications, onThemeChange, onMotionChange, notificationOptions, onNotificationOptions, onCopy, keepPrivate, onKeepPrivate, onCommand)
    }

    if (addDevice) AddDeviceSheet(state, onDismiss = { addDevice = false }, onScan = { addDevice = false; scanCode = true }) { address ->
        addDevice = false
        onCommand("connect", listOf("address" to address))
    }
    if (scanCode && state.running) ScanCodeDialog(
        onDismiss = { scanCode = false },
        onUseAddress = { scanCode = false; addDevice = true },
        onCode = { payload -> scanCode = false; onScanCode(payload) },
    )
    state.pairingRequestToDisplay()?.let { request ->
        AlertDialog(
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
                text = { Text(outgoing.failure ?: stringResource(R.string.pairing_ended_help, outgoing.peerName ?: stringResource(R.string.pairing_it))) },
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
    snapshot.fileOffers.firstOrNull()?.let { offer ->
        val from = snapshot.peers.find { it.id == offer.peerId }?.name ?: stringResource(R.string.device_fallback_name)
        AlertDialog(onDismissRequest = { },
            title = { Text(stringResource(R.string.offer_title, from, offer.fileName)) },
            text = { Text(stringResource(R.string.offer_size, formatBytes(offer.size))) },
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
                    if (peers.none { it.online }) Text(stringResource(R.string.phone_no_connected_device), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (pendingShare.files.isNotEmpty() && state.sendQueue.active) Text(stringResource(R.string.phone_finish_queue), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    // Offline devices stay listed, with the reason, instead of vanishing.
                    peers.forEach { peer ->
                        Button(onClick = { onShareTo(peer.id) }, modifier = Modifier.fillMaxWidth(), enabled = peer.online && (pendingShare.files.isEmpty() || !state.sendQueue.active)) {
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
    val status = if (battery.charging) "Charging" else if (battery.level == 100) "Full" else "Battery"
    Surface(color = tint.copy(alpha = .08f), shape = RoundedCornerShape(12.dp),
        modifier = Modifier.semantics(mergeDescendants = true) { contentDescription = "$status ${battery.level} percent" }) {
        Row(Modifier.padding(horizontal = 10.dp, vertical = 7.dp), horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(if (battery.charging) Icons.Outlined.BatteryChargingFull else Icons.Outlined.BatteryFull, null, tint = tint, modifier = Modifier.size(17.dp))
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("${battery.level}%${if (battery.charging) " · Charging" else if (battery.level == 100) " · Full" else ""}", color = tint, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                LinearProgressIndicator(progress = { progress }, modifier = Modifier.width(72.dp).height(3.dp), color = tint,
                    trackColor = tint.copy(alpha = .15f), drawStopIndicator = {})
            }
        }
    }
}

@Composable private fun SettingsPage(snapshot: Snapshot, running: Boolean, theme: ThemeChoice, motion: Boolean, onRename: () -> Unit, onRunningChange: (Boolean) -> Unit, onNotifications: () -> Unit, onThemeChange: (ThemeChoice) -> Unit, onMotionChange: (Boolean) -> Unit, options: NotificationOptions, onOptions: (NotificationOptions) -> Unit, onCopy: (String) -> Unit, keepPrivate: Boolean, onKeepPrivate: (Boolean) -> Unit, onCommand: (String, List<Pair<String, String>>) -> Unit) {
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
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { PageHeading("Settings", "This phone and app preferences") }
        item { Text("This phone", style = MaterialTheme.typography.titleLarge) }
        item { ActionTile(Icons.Outlined.Smartphone, snapshot.localDevice.name, "Rename this phone", onClick = onRename) }
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Icon(Icons.Outlined.BatteryFull, null, tint = MaterialTheme.colorScheme.primary)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("Battery", style = MaterialTheme.typography.titleMedium)
                        Text("Each device's page shows whether it can see your battery.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    val local = snapshot.localBattery?.takeIf { running && it.level in 0..100 }
                    if (local != null) BatteryBadge(RemoteBattery(local.level, local.charging), motion)
                    else Text("Unavailable", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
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
        item { Text("Connections", style = MaterialTheme.typography.titleLarge) }
        item { SwitchTile("Pause connections", "Stop finding and connecting to your devices until you resume", !running) { onRunningChange(!it) } }
        item { Text("Appearance", style = MaterialTheme.typography.titleLarge) }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.semantics { contentDescription = "Theme" }) {
                listOf(ThemeChoice.SYSTEM to "Match system", ThemeChoice.LIGHT to "Light", ThemeChoice.DARK to "Dark").forEach { (choice, label) ->
                    FilterChip(selected = theme == choice, onClick = { onThemeChange(choice) }, label = { Text(label) })
                }
            }
        }
        item { SwitchTile("Animations", "Animate page and device changes", motion, onMotionChange) }
        item { Text("Notifications", style = MaterialTheme.typography.titleLarge) }
        item { SwitchTile("Show in media controls", "Show a PC's player in Android media controls", options.media) { onOptions(options.copy(media = it)) } }
        item { SwitchTile("Transfer progress", "Show sending and receiving progress with a cancel action", options.transfers) { onOptions(options.copy(transfers = it)) } }
        item { SwitchTile("Live updates", "Request a status chip for active transfers on supported phones", options.liveUpdates) { onOptions(options.copy(liveUpdates = it)) } }
        if (XiaomiIsland.supported) item { SwitchTile("Xiaomi HyperIsland", "Use Xiaomi's island format when the phone allows it", options.xiaomiIsland) { onOptions(options.copy(xiaomiIsland = it)) } }
        item { SwitchTile("Show titles and file names", "Include details in media and transfer notifications", options.showDetails) { onOptions(options.copy(showDetails = it)) } }
        item { Text("Media notification device", style = MaterialTheme.typography.titleMedium) }
        item { FilterChip(selected = options.mediaPeerId.isBlank(), onClick = { onOptions(options.copy(mediaPeerId = "")) }, label = { Text("Automatic") }) }
        items(snapshot.peers.filter { it.paired }, key = { "media-choice-${it.id}" }) { peer ->
            FilterChip(selected = options.mediaPeerId == peer.id, onClick = { onOptions(options.copy(mediaPeerId = peer.id)) }, label = { Text(peer.name) })
        }
        item { ActionTile(Icons.Outlined.NotificationsNone, "Alerts", "Allow alerts for new devices, files and text", onClick = onNotifications) }
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Connect by address", style = MaterialTheme.typography.titleMedium)
                    Text("On your other device, choose Add device › Other ways and enter one of these addresses.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                    if (!running) Text("Resume connections to use these addresses.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else if (addresses.isEmpty()) Text("Connect this phone to Wi-Fi or your private network.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else addresses.forEach { address ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(address, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                            IconButton(onClick = { onCopy(address) }) { Icon(Icons.Outlined.ContentCopy, "Copy $address") }
                        }
                    }
                }
            }
        }
        item { Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
                Text("Privacy", style = MaterialTheme.typography.titleMedium)
                Text("Adding a device needs the same code on both screens. Connections are encrypted and go directly between your devices.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                Text("Clipboard is shared when you tap Send clipboard. Android keeps background clipboard access private.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                Text("Away from home? Enter the other device's address on your own private network, such as Tailscale.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
        } }
        item { Text("OneConnect 0.1.0 · Early access", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 14.dp)) }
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
    Surface(onClick = onClick, enabled = enabled, modifier = Modifier.alpha(if (enabled) 1f else .5f), shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = .5f)) {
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
            Switch(checked, onChange)
        }
    }
}

@Composable internal fun DevicePermissionToggle(title: String, checked: Boolean, enabled: Boolean, motion: Boolean,
    checkedDescription: String = "Allowed", uncheckedDescription: String = "Blocked", onChange: (Boolean) -> Unit) {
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
                .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onChange)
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

