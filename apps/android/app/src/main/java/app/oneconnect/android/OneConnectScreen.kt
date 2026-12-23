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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable internal fun OneConnectScreen(
    state: AppState,
    theme: ThemeChoice = ThemeChoice.DARK,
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
    /** A device or Add device asked for from outside was opened; asking again must work. */
    onNavigated: () -> Unit = {},
    /** Null in previews and tests, which then show no setup. */
    setup: SetupController? = null,
    showWelcome: Boolean = false,
    onWelcomed: () -> Unit = {},
) = CompositionLocalProvider(LocalMotion provides motion) {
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
    var showSetup by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(initialDevice) { if (initialDevice != null) { showSetup = false; selectedId = initialDevice; destination = Destination.DEVICES; onNavigated() } }
    LaunchedEffect(openAddDevice) { if (openAddDevice) { addDevice = true; onNavigated() } }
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
    val settings: @Composable () -> Unit = {
        SettingsScreen(SettingsState(snapshot, state.running, theme, motion, notificationOptions, keepPrivate, localNetwork), SettingsActions({ rename = true }, onRunningChange, onNotifications, onThemeChange, onMotionChange,
            onNotificationOptions, onCopy, onKeepPrivate, onCommand, onFixLocalNetwork, { selectedId = it; destination = Destination.DEVICES }), setup, onOpenSetup = { showSetup = true })
    }
    when {
        setup != null && showWelcome -> WelcomeFlow(setup) { add -> onWelcomed(); if (add) addDevice = true }
        setup != null && showSetup -> SetupScreen(setup) { showSetup = false }
        else -> AppNavigation(
            state = state, motion = motion, snackbar = snackbar,
            destination = destination, onDestination = { destination = it },
            selectedId = selectedId, onSelect = { selectedId = it },
            navigation = NavigationCallbacks(unread = { id -> unreadCount(id) }, onAdd = { addDevice = true }, onRename = { rename = true }, onRunningChange = onRunningChange, onSelectPairingRequest = onSelectPairingRequest),
            device = device,
            onGroup = onGroup,
            setupCard = setup?.takeIf { it.essentialsLeft > 0 }?.let { { SetupNudge(it.essentialsLeft) { showSetup = true } } },
            settings = settings,
        )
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
            confirmButton = { Button(shape = ControlShape, onClick = { onCommand("stopAction", listOf("peerId" to ring.peerId, "kind" to "ring")) }) { Text(stringResource(R.string.action_stop)) } })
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
                    confirmButton = { Button(shape = ControlShape, onClick = onDismissConnectionFlow) { Text(stringResource(R.string.action_done)) } })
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
            confirmButton = { Button(shape = ControlShape, onClick = { onCommand("answerFileOffer", listOf("offerId" to offer.id, "accept" to "true")) }) { Text(stringResource(R.string.offer_accept)) } },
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
                        Button(shape = ControlShape, onClick = { onShareTo(peer.id) }, modifier = Modifier.fillMaxWidth(), enabled = state.running && (pendingShare.files.isEmpty() || !state.sendQueue.active)) {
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

/** The level in words and as a filling battery. */
@Composable internal fun BatteryBadge(battery: RemoteBattery, motion: Boolean) {
    val colors = MaterialTheme.colorScheme
    val tint = if (battery.level <= 15 && !battery.charging) colors.error else colors.onSurfaceVariant
    val progress by animateFloatAsState(battery.level / 100f,
        animationSpec = if (motion) tween(350, easing = FastOutSlowInEasing) else snap(), label = "battery level")
    val status = stringResource(R.string.phone_battery_status, stringResource(if (battery.charging) R.string.battery_charging else if (battery.level == 100) R.string.battery_full else R.string.phone_battery), battery.level)
    Row(Modifier.semantics(mergeDescendants = true) { contentDescription = status },
        horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
        androidx.compose.foundation.Canvas(Modifier.size(22.dp, 11.dp)) {
            val line = 1.4.dp.toPx()
            val body = androidx.compose.ui.geometry.Size(size.width - 2.6.dp.toPx(), size.height)
            drawRoundRect(tint, size = body, cornerRadius = androidx.compose.ui.geometry.CornerRadius(3.2.dp.toPx()), style = androidx.compose.ui.graphics.drawscope.Stroke(line), alpha = .75f)
            drawRoundRect(tint, androidx.compose.ui.geometry.Offset(size.width - 1.8.dp.toPx(), size.height * .3f), androidx.compose.ui.geometry.Size(1.8.dp.toPx(), size.height * .4f), androidx.compose.ui.geometry.CornerRadius(1.dp.toPx()), alpha = .75f)
            val inset = line * 1.6f
            drawRoundRect(tint, androidx.compose.ui.geometry.Offset(inset, inset), androidx.compose.ui.geometry.Size(((body.width - inset * 2) * progress).coerceAtLeast(1f), size.height - inset * 2), androidx.compose.ui.geometry.CornerRadius(1.6.dp.toPx()))
        }
        Text(stringResource(if (battery.charging) R.string.phone_battery_charging else if (battery.level == 100) R.string.phone_battery_full else R.string.battery_percent, battery.level), color = tint, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable internal fun PageHeading(title: String, subtitle: String) {
    Column(Modifier.padding(top = 4.dp, bottom = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, style = MaterialTheme.typography.headlineMedium, modifier = Modifier.semantics { heading() })
        Text(subtitle, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable internal fun EmptyCard(icon: ImageVector, title: String, description: String) {
    Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface, border = hairline()) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 28.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(icon, null, Modifier.padding(bottom = 6.dp).size(28.dp), tint = MaterialTheme.colorScheme.outline)
            Text(title, style = MaterialTheme.typography.titleMedium, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            Text(description, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        }
    }
}

/** A permission another device has here. The row is the switch, and says what it allows now. */
@Composable internal fun DevicePermissionToggle(title: String, checked: Boolean, enabled: Boolean, shape: androidx.compose.ui.graphics.Shape = androidx.compose.ui.graphics.RectangleShape,
    checkedDescription: String = stringResource(R.string.phone_allowed), uncheckedDescription: String = stringResource(R.string.phone_blocked), onChange: (Boolean) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Surface(shape = shape, color = colors.surface) {
        Row(Modifier.fillMaxWidth().toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = { Haptics.toggle(it); onChange(it) })
            .semantics { contentDescription = title; stateDescription = if (checked) checkedDescription else uncheckedDescription }
            .padding(horizontal = 16.dp, vertical = 11.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(if (checked) checkedDescription else uncheckedDescription, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
            Switch(checked, onCheckedChange = null, enabled = enabled)
        }
    }
}

/** Above the devices while something that keeps the connection alive is off. */
@Composable private fun SetupNudge(left: Int, onOpen: () -> Unit) {
    Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.tertiaryContainer, contentColor = MaterialTheme.colorScheme.onSurface) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 10.dp, top = 10.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(pluralStringResource(R.plurals.phone_setup_left, left, left), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f).padding(end = 12.dp))
            Button(onClick = { Haptics.play(Haptics.Kind.TAP); onOpen() }, shape = ControlShape) { Text(stringResource(R.string.phone_setup_home_action)) }
        }
    }
}
