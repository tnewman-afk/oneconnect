@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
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
import kotlin.math.cos
import kotlin.math.sin

private enum class Screen(val title: String, val icon: ImageVector) {
    DEVICES("Devices", Icons.Outlined.Devices),
    TRANSFERS("Transfers", Icons.Outlined.SwapVert),
    INBOX("Inbox", Icons.AutoMirrored.Outlined.Chat),
    SETTINGS("Settings", Icons.Outlined.Tune),
}

@Composable fun OneConnectScreen(
    state: AppState,
    dark: Boolean,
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
    onThemeChange: (Boolean) -> Unit,
    onMotionChange: (Boolean) -> Unit,
    onShareTo: (String) -> Unit,
    onDiscardShare: () -> Unit,
    onClearMessage: () -> Unit,
    onCancelFileQueue: () -> Unit = {},
    onSelectPairingRequest: (String) -> Unit = {},
    onDismissConnectionFlow: () -> Unit = {},
    onScanCode: (String) -> Unit = {},
) {
    var screen by remember { mutableStateOf(Screen.DEVICES) }
    var addDevice by remember { mutableStateOf(false) }
    var scanCode by remember { mutableStateOf(false) }
    var selectedPeer by remember { mutableStateOf<Peer?>(null) }
    var textPeer by remember { mutableStateOf<Peer?>(null) }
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
                Screen.entries.forEach { item ->
                    NavigationBarItem(
                        selected = screen == item, onClick = { screen = item },
                        icon = { Icon(item.icon, item.title) }, label = { Text(item.title, fontSize = 11.sp) },
                        colors = NavigationBarItemDefaults.colors(indicatorColor = MaterialTheme.colorScheme.primary.copy(alpha = .14f)),
                    )
                }
            }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(36.dp).clip(RoundedCornerShape(11.dp)).background(MaterialTheme.colorScheme.primary), contentAlignment = Alignment.Center) {
                    Icon(Icons.Outlined.Link, null, tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(24.dp))
                }
                Text("oneconnect", fontSize = 21.sp, fontWeight = FontWeight.Bold, letterSpacing = (-.6).sp, modifier = Modifier.padding(start = 10.dp).weight(1f))
                IconButton(onClick = { addDevice = true }, enabled = state.running && !state.busy && state.outgoingConnection == null) { Icon(Icons.Outlined.Add, "Add a device") }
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
                    Screen.DEVICES -> DevicesPage(snapshot, state.running, motion, { addDevice = true }, { selectedPeer = it }, onRunningChange,
                        state.outgoingConnection, onSelectPairingRequest)
                    Screen.TRANSFERS -> TransfersPage(snapshot, state.sendQueue, onCancelFileQueue, { receivedFile = it }) { onCommand("cancelTransfer", listOf("transferId" to it)) }
                    Screen.INBOX -> InboxPage(snapshot, onCopy)
                    Screen.SETTINGS -> SettingsPage(snapshot, state.running, dark, motion, { rename = true }, onRunningChange, onNotifications, onThemeChange, onMotionChange)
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
            title = { Text("Pair with ${request.peerName}?") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
                    Text("Check that this code matches on both devices.")
                    Text(request.verificationCode, fontSize = 30.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.5.sp, color = MaterialTheme.colorScheme.primary)
                    if (request.approvedLocally) Text("Waiting for the other device to confirm…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else Text("Only confirm if you started this connection and both screens show the same code.", style = MaterialTheme.typography.bodyMedium)
                    Text("Paired devices can send text and files to this phone.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            confirmButton = { Button(enabled = !request.approvedLocally && !state.busy, onClick = { onCommand("approvePairing", listOf("requestId" to request.id)) }) { Text("Codes match") } },
            dismissButton = { TextButton(enabled = !state.busy, onClick = { onCommand("rejectPairing", listOf("requestId" to request.id)) }) { Text("Reject") } },
        )
    }
    state.outgoingConnection?.let { outgoing ->
        when (outgoing.phase) {
            ConnectionPhase.CONNECTING -> AlertDialog(onDismissRequest = { },
                title = { Text("Connecting to your device") },
                text = { Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    if (motion) CircularProgressIndicator(Modifier.size(28.dp))
                    else Icon(Icons.Outlined.Link, null, modifier = Modifier.size(28.dp), tint = MaterialTheme.colorScheme.primary)
                    Text(if (outgoing.fromScan) "Confirming your scanned device." else "Waiting for the device at ${outgoing.address}.")
                } },
                confirmButton = { TextButton(onClick = onDismissConnectionFlow) { Text("Close") } })
            ConnectionPhase.ENDED -> AlertDialog(onDismissRequest = onDismissConnectionFlow,
                title = { Text("Connection ended") },
                text = { Text(outgoing.failure ?: "This device is no longer waiting. Try again when both devices are ready.") },
                confirmButton = { Button(enabled = state.running && !state.busy, onClick = {
                    if (outgoing.fromScan) { onDismissConnectionFlow(); scanCode = true }
                    else onCommand("connect", listOf("address" to outgoing.address))
                }) { Text(if (outgoing.fromScan) "Scan a new code" else "Try again") } },
                dismissButton = { TextButton(onClick = onDismissConnectionFlow) { Text("Close") } })
            ConnectionPhase.CONNECTED -> AlertDialog(onDismissRequest = onDismissConnectionFlow,
                icon = { Icon(Icons.Outlined.CheckCircle, null, tint = MaterialTheme.colorScheme.primary) },
                title = { Text("Connected to ${outgoing.peerName ?: "your device"}") },
                text = { Text("You're ready to share files, text and links.") },
                confirmButton = { Button(onClick = onDismissConnectionFlow) { Text("Done") } })
            ConnectionPhase.WAITING -> Unit
        }
    }
    if (state.outgoingConnection == null && state.incomingPairing != null && state.pairingRequestToDisplay() == null) {
        val selected = state.incomingPairing
        val paired = snapshot.peers.any { it.id == selected.peerId && it.paired && it.online }
        AlertDialog(onDismissRequest = onDismissConnectionFlow,
            title = { Text(if (paired) "Connected to ${selected.peerName}" else "Request ended") },
            text = { Text(if (paired) "You're ready to share files, text and links." else "${selected.peerName} is no longer waiting to pair.") },
            confirmButton = { TextButton(onClick = onDismissConnectionFlow) { Text(if (paired) "Done" else "Close") } })
    }
    selectedPeer?.let { peer ->
        val livePeer = snapshot.peers.find { it.id == peer.id } ?: peer
        ModalBottomSheet(onDismissRequest = { selectedPeer = null }, containerColor = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(livePeer.name, style = MaterialTheme.typography.headlineMedium)
                Text(if (livePeer.paired) "${livePeer.platform.replaceFirstChar(Char::uppercase)} · ${if (livePeer.online) "Connected" else "Offline"}" else "Compare a code to connect securely", color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (livePeer.paired && livePeer.online) {
                    livePeer.visibleBattery()?.let { BatteryBadge(it, motion) }
                        ?: Text("Battery unavailable", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
                if (!livePeer.online || !livePeer.paired) {
                    Button(onClick = { selectedPeer = null; onCommand("connect", listOf("address" to livePeer.address)) }, modifier = Modifier.fillMaxWidth(), enabled = state.running && !state.busy && livePeer.address.isNotBlank()) {
                        Text(if (livePeer.paired) "Reconnect" else "Pair device")
                    }
                }
                if (livePeer.paired && livePeer.online) {
                    ActionTile(Icons.AutoMirrored.Outlined.Send, "Send files", if (state.sendQueue.active) "A file queue is already running" else "Choose photos or documents · up to 32", enabled = !state.sendQueue.active) { selectedPeer = null; onPickFile(livePeer.id) }
                    ActionTile(Icons.Outlined.ContentPaste, "Send clipboard", "Share what's copied on this phone") { selectedPeer = null; textDraft = onClipboard(); textPeer = livePeer }
                    ActionTile(Icons.AutoMirrored.Outlined.Chat, "Send text", "A note, a link, a little something") { selectedPeer = null; textDraft = ""; textPeer = livePeer }
                }
                if (livePeer.paired) {
                    Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("Allow from this device", style = MaterialTheme.typography.titleLarge)
                        Text("Choose what ${livePeer.name} can send to this phone.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                    }
                    DevicePermissionToggle("Files and photos", livePeer.permissions.receiveFiles, state.running && !state.busy, motion) { allow ->
                        onCommand("setPermission", listOf("peerId" to livePeer.id, "permission" to "files", "value" to if (allow) "allow" else "block"))
                    }
                    DevicePermissionToggle("Text and links", livePeer.permissions.receiveText, state.running && !state.busy, motion) { allow ->
                        onCommand("setPermission", listOf("peerId" to livePeer.id, "permission" to "text", "value" to if (allow) "allow" else "block"))
                    }
                    Column(Modifier.padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("Share from this phone", style = MaterialTheme.typography.titleLarge)
                        Text("Let ${livePeer.name} see this phone's charge level. Battery sharing starts off.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                    }
                    DevicePermissionToggle("Share my battery", livePeer.permissions.shareBattery, state.running && !state.busy, motion,
                        checkedDescription = "Sharing", uncheckedDescription = "Private") { allow ->
                        onCommand("setPermission", listOf("peerId" to livePeer.id, "permission" to "battery", "value" to if (allow) "allow" else "block"))
                    }
                    TextButton(onClick = { selectedPeer = null; unpair = livePeer }, modifier = Modifier.fillMaxWidth()) { Text("Forget device", color = MaterialTheme.colorScheme.error) }
                }
            }
        }
    }
    textPeer?.let { peer ->
        AlertDialog(onDismissRequest = { textPeer = null }, title = { Text("Send to ${peer.name}") },
            text = { OutlinedTextField(value = textDraft, onValueChange = { textDraft = it }, label = { Text("Text or link") }, modifier = Modifier.fillMaxWidth(), minLines = 3, maxLines = 8) },
            confirmButton = { Button(enabled = textDraft.isNotBlank(), onClick = { onSendText(peer.id, textDraft); textPeer = null }) { Text("Send") } },
            dismissButton = { TextButton(onClick = { textPeer = null }) { Text("Cancel") } },
        )
    }
    if (rename) {
        var name by remember { mutableStateOf(snapshot.localDevice.name) }
        AlertDialog(onDismissRequest = { rename = false }, title = { Text("Name this phone") },
            text = { OutlinedTextField(name, { name = it.take(64) }, label = { Text("Device name") }, singleLine = true) },
            confirmButton = { Button(enabled = name.isNotBlank() && state.running, onClick = { rename = false; onRename(name) }) { Text("Save") } },
            dismissButton = { TextButton(onClick = { rename = false }) { Text("Cancel") } },
        )
    }
    unpair?.let { peer ->
        AlertDialog(onDismissRequest = { unpair = null }, title = { Text("Forget ${peer.name}?") }, text = { Text("To connect again, you'll need to compare a new code on both devices.") },
            confirmButton = { TextButton(onClick = { unpair = null; onCommand("unpair", listOf("peerId" to peer.id)) }) { Text("Forget device") } },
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
                    Text(if (pendingShare.files.isNotEmpty()) "${pendingShare.files.size} file${if (pendingShare.files.size == 1) "" else "s"} ready to share" else "Your text is ready to share")
                    val peers = snapshot.peers.filter { it.paired && it.online }
                    if (peers.isEmpty()) Text("Pair a device first, then share again.", color = MaterialTheme.colorScheme.onSurfaceVariant)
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
            Text("ALL YOUR SCREENS, ONE PLACE", color = MaterialTheme.colorScheme.primary, fontSize = 10.sp, letterSpacing = 1.6.sp, fontWeight = FontWeight.Bold)
            Text("Your devices.\nTogether.", style = MaterialTheme.typography.displaySmall, modifier = Modifier.padding(top = 12.dp))
            Text("Less friction. More flow.", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 10.dp))
        }
        item {
            Surface(shape = RoundedCornerShape(28.dp), color = MaterialTheme.colorScheme.surface, modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(18.dp)) {
                    ConnectionOrbit(running, motion)
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box(Modifier.size(7.dp).clip(CircleShape).background(if (running) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline))
                        Text(if (running) "${snapshot.localDevice.name} is ready" else "Connections are paused", style = MaterialTheme.typography.titleMedium)
                    }
                    Text(if (running) "${snapshot.peers.count { it.online && it.paired }} connected · Nearby discovery ${if (snapshot.discoveryRunning) "on" else "unavailable"}" else "Tap below when you're ready", color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp, modifier = Modifier.padding(top = 7.dp))
                    if (!running) Button(onClick = { onRunningChange(true) }, modifier = Modifier.padding(top = 14.dp)) { Text("Connect") }
                }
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
        item {
            Row(Modifier.fillMaxWidth().padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Your devices", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                Surface(color = MaterialTheme.colorScheme.surfaceVariant, shape = CircleShape) { Text("${snapshot.peers.size}", Modifier.padding(horizontal = 11.dp, vertical = 4.dp), fontSize = 12.sp) }
            }
        }
        if (snapshot.peers.isEmpty()) item {
            EmptyCard(Icons.Outlined.WifiFind, "Looking for your devices", "Open OneConnect on another device connected to your Wi-Fi. You can also add it by address.")
        }
        items(snapshot.peers, key = { it.id }) { peer ->
            var visible by remember(peer.id) { mutableStateOf(!motion) }
            LaunchedEffect(peer.id) { delay(40); visible = true }
            AnimatedVisibility(visible, enter = if (motion) fadeIn(tween(250)) + expandVertically(spring(stiffness = Spring.StiffnessLow)) else EnterTransition.None) {
                DeviceCard(peer, motion) { onSelect(peer) }
            }
        }
        item { OutlinedButton(onClick = onAdd, enabled = running, modifier = Modifier.fillMaxWidth().height(52.dp), shape = RoundedCornerShape(16.dp)) { Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(8.dp)); Text("Add a device") } }
        item { Text("Local connections need no account. You choose which devices to trust.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 5.dp, bottom = 12.dp)) }
    }
}

@Composable private fun ConnectionOrbit(running: Boolean, motion: Boolean) {
    val primary = MaterialTheme.colorScheme.primary
    val outline = MaterialTheme.colorScheme.outline
    // Read animated state in the draw phase so the surrounding UI is not recomposed at 60 Hz.
    val rotation = if (motion && running) {
        val transition = rememberInfiniteTransition(label = "orbit")
        transition.animateFloat(0f, 360f, infiniteRepeatable(tween(16000, easing = LinearEasing)), label = "orbit angle")
    } else rememberUpdatedState(25f)
    val halo = remember(primary) { Brush.radialGradient(listOf(primary.copy(alpha = .2f), Color.Transparent)) }
    Box(Modifier.size(206.dp), contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val center = Offset(size.width / 2, size.height / 2)
            listOf(.32f, .42f, .49f).forEach { scale -> drawCircle(outline.copy(alpha = .5f), size.width * scale, center, style = Stroke(1.dp.toPx())) }
            drawCircle(halo, size.width * .41f, center)
            listOf(0f, 140f, 245f).forEachIndexed { i, offset ->
                val radians = (rotation.value + offset) * Math.PI / 180
                val radius = size.width * if (i == 0) .42f else .32f
                val point = Offset(center.x + cos(radians).toFloat() * radius, center.y + sin(radians).toFloat() * radius)
                drawCircle(if (i == 0) Lime else primary, if (i == 0) 7.dp.toPx() else 4.dp.toPx(), point)
            }
        }
        Box(Modifier.size(74.dp).clip(RoundedCornerShape(24.dp)).background(primary.copy(alpha = .12f)).border(1.dp, primary.copy(alpha = .4f), RoundedCornerShape(24.dp)), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.Phonelink, null, tint = primary, modifier = Modifier.size(38.dp))
        }
    }
}

@Composable private fun DeviceCard(peer: Peer, motion: Boolean, onClick: () -> Unit) {
    Surface(onClick = onClick, shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically) {
            val icon = if (peer.platform.lowercase() == "android") Icons.Outlined.Smartphone else Icons.Outlined.Laptop
            Box(Modifier.size(52.dp).clip(RoundedCornerShape(17.dp)).background(MaterialTheme.colorScheme.primary.copy(alpha = .1f)), contentAlignment = Alignment.Center) { Icon(icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(28.dp)) }
            Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                Text(peer.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(if (!peer.paired) "Nearby · Ready to pair" else if (peer.online) "Connected" else "Offline", color = if (peer.paired && peer.online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp, modifier = Modifier.padding(top = 4.dp))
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
                Text("${battery.level}%${if (battery.charging) " · Charging" else if (battery.level == 100) " · Full" else ""}", color = tint, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                LinearProgressIndicator(progress = { progress }, modifier = Modifier.width(72.dp).height(3.dp), color = tint,
                    trackColor = tint.copy(alpha = .15f), drawStopIndicator = {})
            }
        }
    }
}

@Composable private fun TransfersPage(snapshot: Snapshot, queue: SendQueueState, onCancelQueue: () -> Unit, onReceivedFile: (Transfer) -> Unit, onCancel: (String) -> Unit) {
    val completed = snapshot.transfers.filter { it.direction == "receive" && it.status == "complete" }.map { it.id }
    val saved by produceState<List<Transfer>>(emptyList(), snapshot.receiveDirectory, completed) {
        value = withContext(Dispatchers.IO) {
            val directory = java.io.File(snapshot.receiveDirectory)
            if (!directory.isDirectory) emptyList() else runCatching {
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
        item { PageHeading("Transfers", "Big files. Small effort.") }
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
        if (snapshot.transfers.isEmpty() && saved.isEmpty() && queue.files.isEmpty()) item { EmptyCard(Icons.Outlined.SwapVert, "A clean slate", "Send files from a device card. Received files will appear here too.") }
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
        item { PageHeading("Inbox", "Good things, passed along.") }
        if (snapshot.messages.isEmpty()) item { EmptyCard(Icons.AutoMirrored.Outlined.Chat, "Nothing here yet", "Text, links and copied snippets from your devices land here.") }
        items(snapshot.messages.asReversed(), key = { it.id }) { message ->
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

@Composable private fun SettingsPage(snapshot: Snapshot, running: Boolean, dark: Boolean, motion: Boolean, onRename: () -> Unit, onRunningChange: (Boolean) -> Unit, onNotifications: () -> Unit, onThemeChange: (Boolean) -> Unit, onMotionChange: (Boolean) -> Unit) {
    val addresses by produceState<List<String>>(emptyList(), snapshot.localDevice.port) {
        while (true) {
            value = withContext(Dispatchers.IO) {
                runCatching {
                    java.net.NetworkInterface.getNetworkInterfaces().toList().filter { it.isUp && !it.isLoopback }
                        .flatMap { it.inetAddresses.toList() }.filterIsInstance<java.net.Inet4Address>()
                        .filterNot { it.isLoopbackAddress || it.isLinkLocalAddress }
                        .mapNotNull { it.hostAddress?.let { host -> "$host:${snapshot.localDevice.port}" } }.distinct()
                }.getOrDefault(emptyList())
            }
            delay(5000)
        }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { PageHeading("Make it yours", "A few details. Your kind of flow.") }
        item { ActionTile(Icons.Outlined.Smartphone, snapshot.localDevice.name, "Change this phone's name", onClick = onRename) }
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Row(Modifier.fillMaxWidth().padding(18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Icon(Icons.Outlined.BatteryFull, null, tint = MaterialTheme.colorScheme.primary)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("This phone's battery", style = MaterialTheme.typography.titleMedium)
                        Text("Choose who can see it in each device's settings.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    val local = snapshot.localBattery?.takeIf { running && it.level in 0..100 }
                    if (local != null) BatteryBadge(RemoteBattery(local.level, local.charging), motion)
                    else Text("Unavailable", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        item { SwitchTile("Keep devices connected", "Show this phone to nearby devices", running, onRunningChange) }
        item { SwitchTile("Dark appearance", "A softer glow after hours", dark, onThemeChange) }
        item { SwitchTile("Animations", "Gentle motion throughout the app", motion, onMotionChange) }
        item { ActionTile(Icons.Outlined.NotificationsNone, "Connection alerts", "Allow pairing and received item alerts", onClick = onNotifications) }
        item {
            Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Connect by address", style = MaterialTheme.typography.titleMedium)
                    Text("On your other device, choose Add a device and enter one of these addresses.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                    if (!running) Text("Start connections to use these addresses.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else if (addresses.isEmpty()) Text("Connect this phone to Wi-Fi or your private network.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else addresses.forEach { Text(it, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold) }
                }
            }
        }
        item { Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
                Text("Private by design", style = MaterialTheme.typography.titleMedium)
                Text("Pairing needs matching codes on both devices. Connections are encrypted. Your data travels directly between devices.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                Text("Clipboard is shared when you tap Send clipboard. Android keeps background clipboard access private.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                Text("Away from home? Enter the other device's address on your own private network, such as Tailscale.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
        } }
        item { Text("OneConnect 0.1.0 · Early access", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 14.dp)) }
    }
}

@Composable private fun PageHeading(title: String, subtitle: String) {
    Column(Modifier.padding(top = 4.dp, bottom = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, style = MaterialTheme.typography.headlineMedium)
        Text(subtitle, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable private fun EmptyCard(icon: ImageVector, title: String, description: String) {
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
    AlertDialog(onDismissRequest = onDismiss, title = { Text("Add a device") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                FilledTonalButton(onClick = onScan, modifier = Modifier.fillMaxWidth()) {
                    Icon(Icons.Outlined.QrCodeScanner, null, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(10.dp))
                    Text("Scan a code")
                }
                Text("Show a pairing code in OneConnect on your computer, then scan it here.", style = MaterialTheme.typography.bodyMedium)
                HorizontalDivider()
                Text("Enter the address shown in OneConnect on your other device.")
                OutlinedTextField(address, { address = it; error = null }, label = { Text("IP address and port") }, placeholder = { Text("192.168.1.5:45454") }, singleLine = true, isError = error != null,
                    supportingText = { Text(error ?: "Works on your Wi-Fi or your private network") })
            }
        },
        confirmButton = { Button(enabled = address.isNotBlank(), onClick = { runCatching { requireManualAddress(address) }.onSuccess(onConnect).onFailure { error = it.message } }) { Text("Connect") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
