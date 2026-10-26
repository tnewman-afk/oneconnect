@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.activity.compose.BackHandler
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.Image
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private enum class Screen(val title: String, val icon: ImageVector) {
    DEVICES("Devices", Icons.Outlined.Devices),
    TRANSFERS("Transfers", Icons.Outlined.SwapVert),
    INBOX("Inbox", Icons.AutoMirrored.Outlined.Chat),
    SETTINGS("Settings", Icons.Outlined.Tune),
}

private enum class DeviceTab(val title: String, val icon: ImageVector) {
    OVERVIEW("Device", Icons.Outlined.Devices), FILES("Files", Icons.Outlined.Folder),
    PHOTOS("Photos", Icons.Outlined.PhotoLibrary), MEDIA("Media", Icons.Outlined.PlayCircle),
    ACTIVITY("Activity", Icons.Outlined.SwapVert),
}
private fun Snapshot.forPeer(id: String) = copy(transfers = transfers.filter { it.peerId == id }, messages = messages.filter { it.peerId == id })
private fun SendQueueState.forPeer(id: String) = if (files.firstOrNull()?.peerId == id) this else SendQueueState()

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
) {
    var screen by rememberSaveable { mutableStateOf(Screen.DEVICES) }
    var addDevice by remember { mutableStateOf(false) }
    var scanCode by remember { mutableStateOf(false) }
    var selectedId by rememberSaveable { mutableStateOf<String?>(null) }
    var deviceTab by rememberSaveable { mutableStateOf(DeviceTab.OVERVIEW) }
    val selectedPeer = state.snapshot.peers.find { it.id == selectedId }
    BackHandler(enabled = selectedId != null) { selectedId = null; screen = Screen.DEVICES }
    LaunchedEffect(selectedId, state.snapshot.peers.map { it.id }) {
        if (selectedId != null && selectedPeer == null) { selectedId = null; screen = Screen.DEVICES }
    }
    var textPeer by remember { mutableStateOf<Peer?>(null) }
    var clipboardDraft by remember { mutableStateOf(false) }
    var textDraft by remember { mutableStateOf("") }
    var rename by remember { mutableStateOf(false) }
    var unpair by remember { mutableStateOf<Peer?>(null) }
    var receivedFile by remember { mutableStateOf<Transfer?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val snapshot = state.snapshot
    LaunchedEffect(state.running) {
        if (!state.running) { scanCode = false; addDevice = false }
    }
    LaunchedEffect(state.sendQueue.files.firstOrNull()?.id) {
        if (state.sendQueue.active) screen = Screen.TRANSFERS
    }
    LaunchedEffect(state.error, state.notice) {
        (state.error ?: state.notice)?.let { snackbar.showSnackbar(it); onClearMessage() }
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        snackbarHost = { SnackbarHost(snackbar) },
        bottomBar = {
            NavigationBar(containerColor = MaterialTheme.colorScheme.background, tonalElevation = 0.dp) {
                if (selectedPeer != null) DeviceTab.entries.forEach { item ->
                    NavigationBarItem(selected = deviceTab == item && screen == Screen.DEVICES,
                        onClick = { deviceTab = item; screen = Screen.DEVICES },
                        icon = { Icon(item.icon, item.title) }, label = { Text(item.title) },
                        colors = NavigationBarItemDefaults.colors(indicatorColor = MaterialTheme.colorScheme.primary.copy(alpha = .14f)))
                } else Screen.entries.forEach { item ->
                    NavigationBarItem(selected = screen == item, onClick = { screen = item },
                        icon = { Icon(item.icon, item.title) }, label = { Text(item.title) },
                        colors = NavigationBarItemDefaults.colors(indicatorColor = MaterialTheme.colorScheme.primary.copy(alpha = .14f)))
                }
            }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                if (selectedPeer != null) IconButton(onClick = { selectedId = null; screen = Screen.DEVICES }) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, "All devices")
                }
                Box(Modifier.size(36.dp).clip(RoundedCornerShape(11.dp)).background(MaterialTheme.colorScheme.primary), contentAlignment = Alignment.Center) {
                    Icon(Icons.Outlined.Link, null, tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(24.dp))
                }
                Text(selectedPeer?.name ?: "oneconnect", maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 21.sp, fontWeight = FontWeight.Bold, letterSpacing = (-.6).sp, modifier = Modifier.padding(start = 10.dp).weight(1f))
                IconButton(onClick = { addDevice = true }, enabled = state.running && !state.busy && state.outgoingConnection == null) { Icon(Icons.Outlined.Add, "Add device") }
            }
            if (state.busy) LinearProgressIndicator(Modifier.fillMaxWidth(), color = MaterialTheme.colorScheme.primary)
            if (state.sendQueue.active) {
                Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.primary.copy(alpha = .08f)).padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onClick = { screen = Screen.TRANSFERS }, modifier = Modifier.weight(1f)) {
                        Text(if (state.sendQueue.cancelling) "Stopping file queue…" else "File queue · ${state.sendQueue.receipt()}", maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    IconButton(onClick = onCancelFileQueue, enabled = !state.sendQueue.cancelling) { Icon(Icons.Outlined.Close, "Cancel file queue") }
                }
            }
            AnimatedContent(
                targetState = screen, label = "page",
                transitionSpec = { if (motion) (fadeIn(tween(200)) + slideInHorizontally(tween(230)) { it / 14 }) togetherWith fadeOut(tween(120)) else EnterTransition.None togetherWith ExitTransition.None },
            ) { current ->
                when (current) {
                    Screen.DEVICES -> if (selectedPeer == null) DevicesPage(snapshot, state.running, motion, { addDevice = true },
                        { selectedId = it.id; deviceTab = DeviceTab.OVERVIEW }, onRunningChange, state.outgoingConnection, onSelectPairingRequest)
                    else when (deviceTab) {
                        DeviceTab.OVERVIEW -> DeviceOverview(selectedPeer, state, motion, onCommand, onPickFile, onPickPhotos,
                            { clipboard -> clipboardDraft = clipboard; textDraft = if (clipboard) onClipboard() else ""; textPeer = selectedPeer },
                            { unpair = selectedPeer }, { screen = Screen.INBOX })
                        DeviceTab.FILES, DeviceTab.PHOTOS -> LibraryPage(selectedPeer, state, deviceTab == DeviceTab.PHOTOS, onCommand, onPublishFiles)
                        DeviceTab.MEDIA -> MediaPage(selectedPeer, state, onCommand)
                        DeviceTab.ACTIVITY -> TransfersPage(snapshot.forPeer(selectedPeer.id), state.sendQueue.forPeer(selectedPeer.id), onCancelFileQueue,
                            { receivedFile = it }, showSaved = false) { onCommand("cancelTransfer", listOf("transferId" to it)) }
                    }
                    Screen.TRANSFERS -> TransfersPage(selectedPeer?.let { snapshot.forPeer(it.id) } ?: snapshot,
                        selectedPeer?.let { state.sendQueue.forPeer(it.id) } ?: state.sendQueue, onCancelFileQueue,
                        { receivedFile = it }, showSaved = selectedPeer == null) { onCommand("cancelTransfer", listOf("transferId" to it)) }
                    Screen.INBOX -> InboxPage(selectedPeer?.let { snapshot.forPeer(it.id) } ?: snapshot, onCopy)
                    Screen.SETTINGS -> SettingsPage(snapshot, state.running, theme, motion, { rename = true }, onRunningChange, onNotifications, onThemeChange, onMotionChange, notificationOptions, onNotificationOptions, onCopy)
                }
            }
        }
    }

    if (addDevice) AddressDialog(onDismiss = { addDevice = false }, onScan = { addDevice = false; scanCode = true }) { address ->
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
            title = { Text("Check the code") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
                    Text("${request.peerName} should show the same code.")
                    Text(request.verificationCode, fontSize = 30.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.5.sp, color = MaterialTheme.colorScheme.primary)
                    if (request.approvedLocally) Text("Waiting for ${request.peerName}…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else Text("Only continue if you started this and both screens show this code.", style = MaterialTheme.typography.bodyMedium)
                    Text("Once added, ${request.peerName} can send you files and text. You choose what else it can do.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            confirmButton = { Button(enabled = !request.approvedLocally && !state.busy, onClick = { onCommand("approvePairing", listOf("requestId" to request.id)) }) { Text("Codes match") } },
            dismissButton = { TextButton(enabled = !state.busy, onClick = { onCommand("rejectPairing", listOf("requestId" to request.id)) }) { Text("Cancel") } },
        )
    }
    state.outgoingConnection?.let { outgoing ->
        when (outgoing.phase) {
            ConnectionPhase.CONNECTING -> AlertDialog(onDismissRequest = { },
                title = { Text("Connecting…") },
                text = { Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    if (motion) CircularProgressIndicator(Modifier.size(28.dp))
                    else Icon(Icons.Outlined.Link, null, modifier = Modifier.size(28.dp), tint = MaterialTheme.colorScheme.primary)
                    Text(if (outgoing.fromScan) "Confirming your scanned device." else "Waiting for the device at ${outgoing.address}.")
                } },
                confirmButton = { TextButton(onClick = onDismissConnectionFlow) { Text("Close") } })
            ConnectionPhase.ENDED -> AlertDialog(onDismissRequest = onDismissConnectionFlow,
                title = { Text("Couldn’t connect") },
                text = { Text(outgoing.failure ?: "This device is no longer waiting. Try again when both devices are ready.") },
                confirmButton = { Button(enabled = state.running && !state.busy, onClick = {
                    if (outgoing.fromScan) { onDismissConnectionFlow(); scanCode = true }
                    else onCommand("connect", listOf("address" to outgoing.address))
                }) { Text(if (outgoing.fromScan) "Scan again" else "Try again") } },
                dismissButton = { TextButton(onClick = onDismissConnectionFlow) { Text("Close") } })
            ConnectionPhase.CONNECTED -> AlertDialog(onDismissRequest = onDismissConnectionFlow,
                icon = { Icon(Icons.Outlined.CheckCircle, null, tint = MaterialTheme.colorScheme.primary) },
                title = { Text("Connected to ${outgoing.peerName ?: "your device"}") },
                text = { Text("You can send files, text and links now.") },
                confirmButton = { Button(onClick = onDismissConnectionFlow) { Text("Done") } })
            ConnectionPhase.WAITING -> Unit
        }
    }
    if (state.outgoingConnection == null && state.incomingPairing != null && state.pairingRequestToDisplay() == null) {
        val selected = state.incomingPairing
        val paired = snapshot.peers.any { it.id == selected.peerId && it.paired && it.online }
        AlertDialog(onDismissRequest = onDismissConnectionFlow,
            title = { Text(if (paired) "Connected to ${selected.peerName}" else "Couldn’t add ${selected.peerName}") },
            text = { Text(if (paired) "You can send files, text and links now." else "${selected.peerName} stopped responding. Make sure OneConnect is open on it, then try again.") },
            confirmButton = { TextButton(onClick = onDismissConnectionFlow) { Text(if (paired) "Done" else "Close") } })
    }
    textPeer?.let { peer ->
        AlertDialog(onDismissRequest = { textPeer = null }, title = { Text(if (clipboardDraft) "Send clipboard to ${peer.name}" else "Send to ${peer.name}") },
            text = { OutlinedTextField(value = textDraft, onValueChange = { textDraft = it }, label = { Text("Message or link") }, modifier = Modifier.fillMaxWidth(), minLines = 3, maxLines = 8) },
            confirmButton = { Button(enabled = textDraft.isNotBlank(), onClick = { if (clipboardDraft) onSendClipboard(peer.id, textDraft) else onSendText(peer.id, textDraft); textPeer = null }) { Text("Send") } },
            dismissButton = { TextButton(onClick = { textPeer = null }) { Text("Cancel") } },
        )
    }
    if (rename) {
        var name by remember { mutableStateOf(snapshot.localDevice.name) }
        val valid = validDeviceName(name)
        AlertDialog(onDismissRequest = { rename = false }, title = { Text("Name this phone") },
            text = { OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, isError = valid == null,
                supportingText = { Text(if (valid == null) NAME_RULE else "Your other devices see this phone as “$valid”.") }) },
            confirmButton = { Button(enabled = valid != null && state.running, onClick = { rename = false; onRename(valid!!) }) { Text("Save") } },
            dismissButton = { TextButton(onClick = { rename = false }) { Text("Cancel") } },
        )
    }
    unpair?.let { peer ->
        AlertDialog(onDismissRequest = { unpair = null }, title = { Text("Forget ${peer.name}?") }, text = { Text("It won’t be able to connect or send you anything until you add it again.") },
            confirmButton = { TextButton(onClick = { unpair = null; onCommand("unpair", listOf("peerId" to peer.id)) }) { Text("Forget") } },
            dismissButton = { TextButton(onClick = { unpair = null }) { Text("Cancel") } },
        )
    }
    receivedFile?.let { file ->
        AlertDialog(onDismissRequest = { receivedFile = null }, title = { Text(file.fileName) }, text = { Text("Save a copy to a folder, or share it with another app.") },
            confirmButton = { Button(onClick = { receivedFile = null; onSaveReceivedFile(file) }) { Text("Save a copy") } },
            dismissButton = { TextButton(onClick = { receivedFile = null; onReceivedFile(file) }) { Text("Share") } },
        )
    }
    if (pendingShare != null) {
        AlertDialog(onDismissRequest = onDiscardShare, title = { Text("Send to a device") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(if (pendingShare.files.isNotEmpty()) "${pendingShare.files.size} file${if (pendingShare.files.size == 1) "" else "s"} to send" else "Text to send")
                    val peers = snapshot.peers.filter { it.paired && it.online }
                    if (peers.isEmpty()) Text("None of your devices is connected. Open OneConnect on the device you want, then share again.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (pendingShare.files.isNotEmpty() && state.sendQueue.active) Text("Finish or cancel the current file queue first.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    peers.forEach { peer -> Button(onClick = { onShareTo(peer.id) }, modifier = Modifier.fillMaxWidth(), enabled = pendingShare.files.isEmpty() || !state.sendQueue.active) { Text(peer.name) } }
                }
            }, confirmButton = { TextButton(onClick = onDiscardShare) { Text("Cancel") } },
        )
    }
}

@Composable private fun DevicesPage(snapshot: Snapshot, running: Boolean, motion: Boolean, onAdd: () -> Unit, onSelect: (Peer) -> Unit,
    onRunningChange: (Boolean) -> Unit, outgoing: OutgoingConnection?, onSelectPairingRequest: (String) -> Unit) {
    val incomingRequests = snapshot.pairingRequests.filter {
        !(it.id == outgoing?.receipt?.pairingRequestId && it.peerId == outgoing?.receipt?.peerId)
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("This phone · ${snapshot.localDevice.name}", style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(if (running) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline))
                    val connected = snapshot.peers.count { it.online && it.paired }
                    Text(if (!running) "Connections are paused" else "${if (connected == 0) "No devices" else if (connected == 1) "1 device" else "$connected devices"} connected · ${if (snapshot.discoveryRunning) "Looking nearby" else "Nearby discovery unavailable"}",
                        color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
                if (!running) Button(onClick = { onRunningChange(true) }, modifier = Modifier.padding(top = 8.dp)) { Text("Resume") }
            }
        }
        if (incomingRequests.isNotEmpty()) {
            item {
                Text("Pairing requests", style = MaterialTheme.typography.titleLarge)
                Text("Review the device name before comparing a code.", color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
            }
            items(incomingRequests, key = { "pairing-${it.id}" }) { request ->
                OutlinedButton(onClick = { onSelectPairingRequest(request.id) }, enabled = running && outgoing == null,
                    modifier = Modifier.fillMaxWidth().testTag("pairing-request-${request.id}")) {
                    Icon(Icons.Outlined.VerifiedUser, null, Modifier.size(18.dp))
                    Text("Review ${request.peerName}", modifier = Modifier.padding(start = 10.dp))
                }
            }
        }
        val yours = snapshot.peers.filter { it.paired }
        val nearby = snapshot.peers.filter { !it.paired }
        item { Text("Your devices", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 10.dp)) }
        if (yours.isEmpty()) item {
            EmptyCard(Icons.Outlined.Devices, "No devices yet", "Add a phone or computer to send files, share your clipboard, control media and more.")
        }
        items(yours, key = { it.id }) { peer ->
            var visible by remember(peer.id) { mutableStateOf(!motion) }
            LaunchedEffect(peer.id) { delay(40); visible = true }
            AnimatedVisibility(visible, enter = if (motion) fadeIn(tween(250)) + expandVertically(spring(stiffness = Spring.StiffnessLow)) else EnterTransition.None) {
                DeviceCard(peer, running, motion) { onSelect(peer) }
            }
        }
        if (nearby.isNotEmpty()) {
            item { Text("Nearby", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 10.dp)) }
            items(nearby, key = { "nearby-${it.id}" }) { peer -> DeviceCard(peer, running, motion) { onSelect(peer) } }
        }
        item { Button(onClick = onAdd, enabled = running, modifier = Modifier.fillMaxWidth().height(52.dp)) { Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(8.dp)); Text("Add device") } }
    }
}

@Composable internal fun deviceIcon(peer: Peer): ImageVector = when (peer.deviceType.takeIf { it != "unknown" } ?: if (peer.platform.lowercase() == "android") "phone" else "desktop") {
    "phone" -> Icons.Outlined.Smartphone
    "tablet" -> Icons.Outlined.TabletAndroid
    "laptop" -> Icons.Outlined.Laptop
    "tv" -> Icons.Outlined.Tv
    else -> Icons.Outlined.DesktopWindows
}

@Composable private fun DeviceCard(peer: Peer, running: Boolean, motion: Boolean, onClick: () -> Unit) {
    Surface(onClick = onClick, shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically) {
            val icon = deviceIcon(peer)
            Box(Modifier.size(52.dp).clip(RoundedCornerShape(17.dp)).background(MaterialTheme.colorScheme.primary.copy(alpha = .1f)), contentAlignment = Alignment.Center) { Icon(icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(28.dp)) }
            Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                Text(peer.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(peer.status(running), color = if (running && peer.paired && peer.online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 4.dp))
                peer.visibleBattery()?.let { battery ->
                    Box(Modifier.padding(top = 9.dp)) { BatteryBadge(battery, motion) }
                }
            }
            Icon(Icons.Outlined.ChevronRight, "Open ${peer.name}", tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable private fun BatteryBadge(battery: RemoteBattery, motion: Boolean) {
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

@Composable private fun TransfersPage(snapshot: Snapshot, queue: SendQueueState, onCancelQueue: () -> Unit, onReceivedFile: (Transfer) -> Unit, showSaved: Boolean = true, onCancel: (String) -> Unit) {
    val completed = snapshot.transfers.filter { it.direction == "receive" && it.status == "complete" }.map { it.id }
    val saved by produceState<List<Transfer>>(emptyList(), snapshot.receiveDirectory, completed) {
        value = withContext(Dispatchers.IO) {
            val directory = java.io.File(snapshot.receiveDirectory)
            if (!showSaved || !directory.isDirectory) emptyList() else runCatching {
                val newest = java.util.PriorityQueue<java.io.File>(compareBy { it.lastModified() })
                java.nio.file.Files.newDirectoryStream(directory.toPath()).use { files ->
                    files.forEach { path ->
                        if (!path.fileName.toString().startsWith('.') && java.nio.file.Files.isRegularFile(path, java.nio.file.LinkOption.NOFOLLOW_LINKS)) {
                            newest.add(path.toFile())
                            if (newest.size > 200) newest.poll()
                        }
                    }
                }
                newest.toList().sortedByDescending { it.lastModified() }.map { file -> Transfer("saved:${file.name}", "", file.name, totalBytes = file.length(), direction = "receive", status = "complete") }
            }.getOrDefault(emptyList())
        }
    }
    val previousFiles = saved.filter { file -> snapshot.transfers.none { it.fileName == file.fileName && it.direction == "receive" && it.status == "complete" } }
    val queueTransfers = queue.files.mapNotNull { it.transferId }.toSet()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { PageHeading("Transfers", "Sent and received files") }
        if (queue.files.isNotEmpty()) item {
            Surface(shape = RoundedCornerShape(24.dp), color = MaterialTheme.colorScheme.primary.copy(alpha = .09f)) {
                Column(Modifier.fillMaxWidth().padding(18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(if (queue.cancelling) "Stopping file queue…" else if (queue.active) "Sending ${queue.files.size} file${if (queue.files.size == 1) "" else "s"}" else "Queue finished", style = MaterialTheme.typography.titleLarge)
                    Text(queue.receipt(), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (queue.active) {
                        Text("Stops the current file and skips the remaining files.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                        TextButton(onClick = onCancelQueue, enabled = !queue.cancelling) { Text("Stop sending") }
                    }
                }
            }
        }
        items(queue.files, key = { "queue:${it.id}" }) { file ->
            val native = snapshot.transfers.find { it.id == file.transferId }
            QueuedFileCard(file, native) { native?.let { onCancel(it.id) } }
        }
        if (snapshot.transfers.isEmpty() && saved.isEmpty() && queue.files.isEmpty()) item { EmptyCard(Icons.Outlined.SwapVert, "No transfers yet", "Send files from a device card. Received files will appear here too.") }
        items(snapshot.transfers.asReversed().filter { it.id !in queueTransfers }, key = { it.id }) { transfer ->
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.fillMaxWidth().padding(18.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(if (transfer.direction == "receive") Icons.Outlined.SouthWest else Icons.Outlined.NorthEast, null, tint = MaterialTheme.colorScheme.primary)
                        Text(transfer.fileName, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 10.dp).weight(1f))
                        if (!transfer.isFinished()) IconButton(onClick = { onCancel(transfer.id) }) { Icon(Icons.Outlined.Close, "Cancel transfer") }
                    }
                    Text("${snapshot.peers.find { it.id == transfer.peerId }?.name ?: "Device"} · ${formatBytes(transfer.totalBytes)}", color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp)
                    if (!transfer.isFinished()) LinearProgressIndicator(progress = { if (transfer.totalBytes == 0L) 0f else (transfer.transferredBytes.toFloat() / transfer.totalBytes).coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                    Text(when (transfer.status) { "hashing" -> "Preparing file…"; "complete" -> "Complete"; "cancelled" -> "Cancelled"; "failed" -> transfer.error ?: "Transfer failed"; else -> "${transfer.status.replaceFirstChar(Char::uppercase)} · ${formatBytes(transfer.transferredBytes)}" }, color = if (transfer.status == "failed") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp)
                    if (transfer.direction == "receive" && transfer.status == "complete") TextButton(onClick = { onReceivedFile(transfer) }) { Icon(Icons.Outlined.IosShare, null, Modifier.size(16.dp)); Spacer(Modifier.width(6.dp)); Text("Save or share") }
                }
            }
        }
        if (previousFiles.isNotEmpty()) item { Text("Saved on this phone", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 12.dp)) }
        items(previousFiles, key = { it.id }) { file ->
            ActionTile(Icons.AutoMirrored.Outlined.InsertDriveFile, file.fileName, "${formatBytes(file.totalBytes)} · Save or share") { onReceivedFile(file) }
        }
    }
}

@Composable private fun QueuedFileCard(file: QueuedFile, native: Transfer?, onCancel: () -> Unit) {
    val status = if (file.status == "interrupted" && native?.isFinished() != true) file.status else native?.status ?: file.status
    val error = if (status == "interrupted") file.error else native?.error ?: file.error
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.fillMaxWidth().padding(18.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.NorthEast, null, tint = MaterialTheme.colorScheme.primary)
                Text(native?.fileName ?: file.fileName, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 10.dp).weight(1f))
                if (native != null && !native.isFinished() && status != "interrupted") IconButton(onClick = onCancel) { Icon(Icons.Outlined.Close, "Cancel ${native.fileName}") }
            }
            Text(file.peerName, color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp)
            if (status == "preparing" || (native != null && !native.isFinished() && status != "interrupted")) {
                val total = if (status == "preparing") file.totalBytes else native?.totalBytes
                val bytes = if (status == "preparing") file.preparedBytes else native?.transferredBytes ?: 0
                if (total != null && total > 0) LinearProgressIndicator(progress = { (bytes.toFloat() / total).coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                else LinearProgressIndicator(Modifier.fillMaxWidth())
            }
            Text(when (status) {
                "queued" -> "Queued"
                "waiting" -> "Waiting for other transfers"
                "preparing" -> "Preparing · ${formatBytes(file.preparedBytes)}${file.totalBytes?.let { " of ${formatBytes(it)}" } ?: ""}"
                "hashing" -> "Checking file…"
                "sending" -> "Sending · ${formatBytes(native?.transferredBytes ?: 0)} of ${formatBytes(native?.totalBytes ?: file.totalBytes ?: 0)}"
                "complete" -> "Sent"
                "cancelled" -> "Cancelled"
                "failed" -> error ?: "This file could not be sent."
                "interrupted" -> error ?: "Transfer interrupted. Check the other device."
                else -> status.replaceFirstChar(Char::uppercase)
            }, color = if (status in listOf("failed", "interrupted")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp)
        }
    }
}

@Composable private fun InboxPage(snapshot: Snapshot, onCopy: (String) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { PageHeading("Inbox", "Text and links from your devices") }
        if (snapshot.received.isEmpty()) item { EmptyCard(Icons.AutoMirrored.Outlined.Chat, "Nothing here yet", "Text, links and copied snippets from your devices land here.") }
        items(snapshot.received.asReversed(), key = { it.id }) { message ->
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.fillMaxWidth().padding(18.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(snapshot.peers.find { it.id == message.peerId }?.name ?: "Your device", color = MaterialTheme.colorScheme.primary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                    Text(message.text, maxLines = 10, overflow = TextOverflow.Ellipsis)
                    TextButton(onClick = { onCopy(message.text) }) { Icon(Icons.Outlined.ContentCopy, null, Modifier.size(16.dp)); Spacer(Modifier.width(6.dp)); Text("Copy") }
                }
            }
        }
    }
}

@Composable private fun SettingsPage(snapshot: Snapshot, running: Boolean, theme: ThemeChoice, motion: Boolean, onRename: () -> Unit, onRunningChange: (Boolean) -> Unit, onNotifications: () -> Unit, onThemeChange: (ThemeChoice) -> Unit, onMotionChange: (Boolean) -> Unit, options: NotificationOptions, onOptions: (NotificationOptions) -> Unit, onCopy: (String) -> Unit) {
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

@Composable private fun DevicePermissionToggle(title: String, checked: Boolean, enabled: Boolean, motion: Boolean,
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

@Composable private fun AddressDialog(onDismiss: () -> Unit, onScan: () -> Unit, onConnect: (String) -> Unit) {
    var address by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(onDismissRequest = onDismiss, title = { Text("Add device") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                FilledTonalButton(onClick = onScan, modifier = Modifier.fillMaxWidth()) {
                    Icon(Icons.Outlined.QrCodeScanner, null, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(10.dp))
                    Text("Scan code")
                }
                Text("On your computer, open OneConnect and choose Add device. Scan the code it shows.", style = MaterialTheme.typography.bodyMedium)
                HorizontalDivider()
                Text("Or connect by address, from Settings on your other device.")
                OutlinedTextField(address, { address = it; error = null }, label = { Text("IP address and port") }, placeholder = { Text("192.168.1.5:45454") }, singleLine = true, isError = error != null,
                    supportingText = { Text(error ?: "Works on your Wi-Fi or your private network") })
            }
        },
        confirmButton = { Button(enabled = address.isNotBlank(), onClick = { runCatching { requireManualAddress(address) }.onSuccess(onConnect).onFailure { error = it.message } }) { Text("Connect") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable private fun DeviceOverview(peer: Peer, state: AppState, motion: Boolean,
    onCommand: (String, List<Pair<String, String>>) -> Unit, onPickFile: (String) -> Unit, onPickPhotos: (String) -> Unit,
    onText: (Boolean) -> Unit, onForget: () -> Unit, onInbox: () -> Unit) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(peer.name, style = MaterialTheme.typography.headlineMedium)
                Text(if (peer.paired) peer.status(state.running) else "Nearby · Add it to send files and text", color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (peer.paired && peer.online) {
                    peer.visibleBattery()?.let { BatteryBadge(it, motion) }
                        ?: Text("Battery unavailable", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
                if (!peer.online || !peer.paired) {
                    Button(onClick = { onCommand("connect", listOf("address" to peer.address)) }, modifier = Modifier.fillMaxWidth(), enabled = state.running && !state.busy && peer.address.isNotBlank()) {
                        Text(if (peer.paired) "Try again" else "Add")
                    }
                }
                if (peer.paired && peer.online) {
                    ActionTile(Icons.AutoMirrored.Outlined.Send, "Send files", if (state.sendQueue.active) "Files are already sending" else "Photos, videos or documents · up to 32", enabled = !state.sendQueue.active) { onPickFile(peer.id) }
                    ActionTile(Icons.Outlined.ContentPaste, "Send clipboard", "Copy this phone's clipboard to ${peer.name}") { onText(true) }
                    ActionTile(Icons.AutoMirrored.Outlined.Chat, "Send text or link", "Write a message or paste a link") { onText(false) }
                }
                if (peer.paired) {
                    ActionTile(Icons.AutoMirrored.Outlined.Chat, "Messages", "Text and links from ${peer.name}", onClick = onInbox)
                    Column(Modifier.padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("${peer.name} can", style = MaterialTheme.typography.titleLarge)
                        Text("You choose what ${peer.name} can do with this phone.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                    }
                    fun grant(permission: String) = { allow: Boolean -> onCommand("setPermission", listOf("peerId" to peer.id, "permission" to permission, "value" to if (allow) "allow" else "block")) }
                    val editable = state.running && !state.busy
                    DevicePermissionToggle("Send you files", peer.permissions.receiveFiles, editable, motion, onChange = grant("files"))
                    DevicePermissionToggle("Send you text and links", peer.permissions.receiveText, editable, motion, onChange = grant("text"))
                    DevicePermissionToggle("See your battery", peer.permissions.shareBattery, editable, motion, onChange = grant("battery"))
                    DevicePermissionToggle("Use your clipboard", peer.permissions.syncClipboard, editable, motion, onChange = grant("clipboard"))
                    Text("Copies sync both ways when ${peer.name} turns this on too, while OneConnect is open on this phone.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    DevicePermissionToggle("Browse your shared files", peer.permissions.shareLibrary, editable, motion, onChange = grant("library"))
                    Text("Only files you add under Shared files.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    TextButton(onClick = { onForget() }, modifier = Modifier.fillMaxWidth()) { Text("Forget device", color = MaterialTheme.colorScheme.error) }
                }
            }
}
