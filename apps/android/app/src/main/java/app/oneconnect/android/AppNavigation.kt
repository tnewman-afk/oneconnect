@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfo
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteItem
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffold
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffoldDefaults
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteType
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Three fixed destinations that never change meaning; a device is pushed on top. */
enum class Destination(@param:StringRes val label: Int, val icon: ImageVector) {
    DEVICES(R.string.nav_devices, Icons.Outlined.Devices),
    ACTIVITY(R.string.nav_activity, Icons.Outlined.History),
    SETTINGS(R.string.nav_settings, Icons.Outlined.Settings),
}

class NavigationCallbacks(
    /** Received items in a device's Activity not yet seen. */
    val unread: (peerId: String) -> Int = { 0 },
    val onAdd: () -> Unit,
    val onRename: () -> Unit,
    val onRunningChange: (Boolean) -> Unit,
    val onSelectPairingRequest: (String) -> Unit,
)

/**
 * The window size picks the chrome: a navigation bar on phones, a rail on
 * wider windows (NavigationSuiteScaffold). On phones the device screen is
 * pushed full screen; at expanded width (≥ 840 dp) devices and the open device
 * sit side by side, like the desktop app. The list-detail split stays hand-built:
 * ListDetailPaneScaffold lost taps in the device's Activity after scrolling.
 */
@Composable internal fun AppNavigation(
    state: AppState, motion: Boolean, snackbar: SnackbarHostState,
    destination: Destination, onDestination: (Destination) -> Unit,
    selectedId: String?, onSelect: (String?) -> Unit,
    navigation: NavigationCallbacks, device: DeviceCallbacks,
    onGroup: GroupAction = { _, _ -> },
    settings: @Composable () -> Unit,
) {
    var newGroup by remember { mutableStateOf(false) }
    if (newGroup) GroupNameDialog("", stringResource(R.string.group_create), { newGroup = false }) { name ->
        newGroup = false
        onGroup("createGroup", mapOf("name" to kotlinx.serialization.json.JsonPrimitive(name), "members" to kotlinx.serialization.json.JsonArray(emptyList())))
    }
    BoxWithConstraints(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        val twoPane = maxWidth >= 840.dp
        val selected = state.snapshot.peers.find { it.id == selectedId }
        val group = state.snapshot.groups.find { groupSelection(it.id) == selectedId }
        val pushed = !twoPane && destination == Destination.DEVICES && (selected != null || group != null)
        BackHandler(enabled = pushed) { onSelect(null) }
        BackHandler(enabled = !pushed && destination != Destination.DEVICES) { onDestination(Destination.DEVICES) }
        val type = if (pushed) NavigationSuiteType.None else NavigationSuiteScaffoldDefaults.calculateFromAdaptiveInfo(currentWindowAdaptiveInfo())
        val rail = type == NavigationSuiteType.NavigationRail || type == NavigationSuiteType.NavigationDrawer
        NavigationSuiteScaffold(
            navigationItems = {
                Destination.entries.forEach { item ->
                    NavigationSuiteItem(selected = destination == item, onClick = { onDestination(item) }, icon = { Icon(item.icon, null) },
                        label = { Text(stringResource(item.label)) }, navigationSuiteType = type)
                }
            },
            navigationSuiteType = type,
            containerColor = MaterialTheme.colorScheme.background,
            primaryActionContent = {
                if (rail) FloatingActionButton(onClick = navigation.onAdd, modifier = Modifier.padding(vertical = 12.dp)) { Icon(Icons.Outlined.Add, stringResource(R.string.action_add_device)) }
            },
        ) {
            Scaffold(
                containerColor = MaterialTheme.colorScheme.background,
                topBar = {
                    state.snapshot.guestUntil?.takeIf { state.running }?.let { until ->
                        val context = androidx.compose.ui.platform.LocalContext.current
                        val endTime = android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(until * 1000))
                        Surface(color = MaterialTheme.colorScheme.tertiaryContainer) {
                            Row(Modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = 16.dp, vertical = 4.dp),
                                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                Icon(Icons.Outlined.Groups, null)
                                Text(stringResource(R.string.guest_banner, endTime), modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                                FilledTonalButton(onClick = { device.command("closeGuestWindow", emptyList()) }) {
                                    Text(stringResource(R.string.guest_stop))
                                }
                            }
                        }
                    }
                },
                snackbarHost = { SnackbarHost(snackbar) },
                floatingActionButton = {
                    // The `expanded` overload hides its label from accessibility services; this one keeps it.
                    if (!rail && !pushed && destination == Destination.DEVICES) ExtendedFloatingActionButton(onClick = navigation.onAdd) {
                        Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(12.dp)); Text(stringResource(R.string.action_add_device))
                    }
                },
            ) { padding ->
                Box(Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
                    when (destination) {
                        Destination.DEVICES -> when {
                            twoPane -> Row(Modifier.fillMaxSize()) {
                                DevicesList(state, motion, selectedId, navigation, device, { onSelect(it) }, { newGroup = true }, Modifier.width(360.dp))
                                VerticalDivider()
                                Box(Modifier.weight(1f)) {
                                    if (selected != null) DeviceScreen(selected, state, motion, onBack = null, callbacks = device)
                                    else if (group != null) GroupScreen(group, state, onBack = null, onGroup = onGroup, paste = device.paste)
                                    else EmptyCard(Icons.Outlined.Devices, stringResource(R.string.phone_choose_device), stringResource(R.string.phone_nothing_open))
                                }
                            }
                            selected != null -> DeviceScreen(selected, state, motion, onBack = { onSelect(null) }, callbacks = device)
                            group != null -> GroupScreen(group, state, onBack = { onSelect(null) }, onGroup = onGroup, paste = device.paste)
                            else -> DevicesList(state, motion, null, navigation, device, { onSelect(it) }, { newGroup = true }, Modifier.fillMaxSize())
                        }
                        Destination.ACTIVITY -> ActivityScreen(state.snapshot, device.activity, device.savedToDownloads)
                        Destination.SETTINGS -> settings()
                    }
                }
            }
        }
    }
}

@Composable private fun DevicesList(state: AppState, motion: Boolean, selectedId: String?, navigation: NavigationCallbacks, device: DeviceCallbacks, onSelect: (String) -> Unit, onNewGroup: () -> Unit, modifier: Modifier) {
    val snapshot = state.snapshot
    val outgoing = state.outgoingConnection
    val requests = snapshot.pairingRequests.filter { !(it.id == outgoing?.receipt?.pairingRequestId && it.peerId == outgoing.receipt.peerId) }
    val yours = snapshot.peers.filter { it.paired }
    val nearby = snapshot.peers.filter { peer -> !peer.paired && snapshot.pairingRequests.none { it.peerId == peer.id } }
    LazyColumn(modifier, contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 96.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineMedium, modifier = Modifier.semantics { heading() })
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.local_this_phone) + " · " + snapshot.localDevice.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    IconButton(onClick = navigation.onRename, enabled = state.running) { Icon(Icons.Outlined.Edit, stringResource(R.string.phone_rename)) }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(if (state.running) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline))
                    val connected = yours.count { it.online }
                    Text(when {
                        !state.running -> stringResource(R.string.phone_paused)
                        connected == 0 -> stringResource(R.string.phone_none_connected)
                        else -> pluralStringResource(R.plurals.phone_connected_count, connected, connected)
                    }, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
                if (!state.running) Button(onClick = { navigation.onRunningChange(true) }, modifier = Modifier.padding(top = 8.dp)) { Text(stringResource(R.string.action_resume)) }
            }
        }
        if (requests.isNotEmpty()) {
            item { SectionHeading(stringResource(R.string.phone_pairing_requests)) }
            items(requests, key = { "pairing-${it.id}" }) { request ->
                OutlinedButton(onClick = { navigation.onSelectPairingRequest(request.id) }, enabled = state.running && outgoing == null,
                    modifier = Modifier.fillMaxWidth().testTag("pairing-request-${request.id}")) {
                    Icon(Icons.Outlined.VerifiedUser, null, Modifier.size(18.dp))
                    Text(stringResource(R.string.phone_review_request, request.peerName), modifier = Modifier.padding(start = 10.dp))
                }
            }
        }
        item { SectionHeading(stringResource(R.string.phone_your_devices)) }
        if (yours.isEmpty()) item { EmptyCard(Icons.Outlined.Devices, stringResource(R.string.devices_empty_title), stringResource(R.string.devices_empty_body)) }
        items(yours, key = { it.id }) { peer -> DeviceCard(peer, state, motion, peer.id == selectedId, navigation.unread(peer.id), { onSelect(peer.id) }, device) }
        if (yours.isNotEmpty()) groupsSection(state, selectedId, onSelect, onNewGroup)
        if (nearby.isNotEmpty()) {
            item { SectionHeading(stringResource(R.string.nearby_title)) }
            items(nearby, key = { "nearby-${it.id}" }) { peer ->
                Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface) {
                    Row(Modifier.fillMaxWidth().padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(deviceIcon(peer), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(peer.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 12.dp).weight(1f))
                        val label = stringResource(R.string.nearby_add_named, peer.name, peer.platform)
                        // Guest sharing (4.10): one file to a device that's open to anyone nearby, without pairing.
                        val guestLabel = stringResource(R.string.guest_send_named, peer.name)
                        val context = androidx.compose.ui.platform.LocalContext.current
                        val pickGuestFile = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
                            if (uri != null) ConnectionRepository.launch { ConnectionRepository.sendAsGuest(context, peer.address, uri) }
                        }
                        TextButton(onClick = { pickGuestFile.launch(arrayOf("*/*")) }, enabled = state.running && peer.address.isNotBlank(),
                            modifier = Modifier.semantics { contentDescription = guestLabel }) { Text(stringResource(R.string.guest_send)) }
                        FilledTonalButton(onClick = { device.command("connect", listOf("address" to peer.address)) }, enabled = state.running && outgoing == null && peer.address.isNotBlank(),
                            modifier = Modifier.semantics { contentDescription = label }) { Text(stringResource(R.string.action_add)) }
                    }
                }
            }
        }
    }
}

@Composable private fun SectionHeading(text: String) {
    Text(text, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 8.dp).semantics { heading() })
}

/** Name, status and battery, with Send and Clipboard right on the card. */
@Composable private fun DeviceCard(peer: Peer, state: AppState, motion: Boolean, selected: Boolean, unread: Int, onOpen: () -> Unit, device: DeviceCallbacks) {
    val online = state.running && peer.online
    val open = stringResource(R.string.phone_open_device, peer.name) + if (unread > 0) ", " + pluralStringResource(R.plurals.device_unread, unread, unread) else ""
    Surface(onClick = onOpen, shape = RoundedCornerShape(Tokens.Radius.card),
        color = if (selected) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surface,
        modifier = Modifier.semantics { contentDescription = open }) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(48.dp).clip(RoundedCornerShape(Tokens.Radius.control)).background(MaterialTheme.colorScheme.primary.copy(alpha = .1f)), contentAlignment = Alignment.Center) {
                    Icon(deviceIcon(peer), null, tint = MaterialTheme.colorScheme.primary)
                }
                Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                    Text(peer.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(peer.status(state.running).text(), color = if (online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
                peer.visibleBattery()?.let { BatteryBadge(it, motion) }
                if (unread > 0) Badge(Modifier.padding(start = 8.dp)) { Text(unread.toString()) }
            }
            if (state.running && peer.paired) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton(onClick = { device.pickFiles(peer.id) }, enabled = !state.sendQueue.active) {
                    Icon(Icons.Outlined.UploadFile, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.action_send_files))
                }
                OutlinedButton(onClick = { device.sendClipboard(peer) }, enabled = online) {
                    Icon(Icons.Outlined.ContentPasteGo, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text(stringResource(R.string.action_send_clipboard))
                }
            }
        }
    }
}

/** One sheet for every way to add a device; Scan code comes first. */
@Composable internal fun AddDeviceSheet(state: AppState, onDismiss: () -> Unit, onScan: () -> Unit, onShowCode: () -> Unit, onBluetoothConnected: (String) -> Unit = {}, onConnect: (String) -> Unit) {
    var otherWays by rememberSaveable { mutableStateOf(false) }
    var address by rememberSaveable { mutableStateOf("") }
    var error by remember { mutableStateOf<UiText?>(null) }
    val nearby = state.snapshot.peers.filter { !it.paired }
    // The default handle is a 32 dp target; the sheet's expand and dismiss actions sit on it.
    ModalBottomSheet(onDismissRequest = onDismiss, dragHandle = {
        Box(Modifier.width(48.dp), contentAlignment = Alignment.Center) { BottomSheetDefaults.DragHandle() }
    }) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text(stringResource(R.string.pairing_title), style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
            Button(onClick = onScan, enabled = state.running, modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
                Icon(Icons.Outlined.QrCodeScanner, null); Spacer(Modifier.width(10.dp)); Text(stringResource(R.string.action_scan_code))
            }
            Text(stringResource(R.string.phone_scan_help), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            OutlinedButton(onClick = onShowCode, enabled = state.running, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                Icon(Icons.Outlined.QrCode2, null); Spacer(Modifier.width(10.dp)); Text(stringResource(R.string.action_show_my_code))
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.nearby_title), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                Text(stringResource(if (state.snapshot.discoveryRunning) R.string.nearby_looking else R.string.nearby_unavailable), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (nearby.isEmpty()) Text(stringResource(R.string.nearby_empty), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            nearby.forEach { peer ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(deviceIcon(peer), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(peer.name, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 12.dp).weight(1f))
                    FilledTonalButton(onClick = { onConnect(peer.address) }, enabled = state.running && peer.address.isNotBlank()) { Text(stringResource(R.string.action_add)) }
                }
            }
            BluetoothSection(state, onBluetoothConnected)
            TextButton(onClick = { otherWays = !otherWays }) {
                Text(stringResource(R.string.pairing_other_ways)); Icon(if (otherWays) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore, null)
            }
            if (otherWays) {
                OutlinedTextField(address, { address = it; error = null }, label = { Text(stringResource(R.string.phone_address_label)) },
                    placeholder = { Text(stringResource(R.string.pairing_address_example)) }, singleLine = true, isError = error != null,
                    supportingText = { Text(error?.text() ?: stringResource(R.string.phone_address_help)) }, modifier = Modifier.fillMaxWidth())
                Button(onClick = { runCatching { requireManualAddress(address) }.onSuccess(onConnect).onFailure { error = it.toUiText(R.string.error_generic) } },
                    enabled = state.running && address.isNotBlank()) { Text(stringResource(R.string.phone_connect)) }
            }
        }
    }
}

/**
 * Add device › Over Bluetooth: PCs paired in Android's Bluetooth settings.
 * Connecting starts the usual pairing (compare codes) with no network at all.
 */
@Composable private fun BluetoothSection(state: AppState, onConnected: (String) -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    var allowed by remember { mutableStateOf(BluetoothLink.allowed(context)) }
    var paired by remember { mutableStateOf(BluetoothLink.paired(context)) }
    var connecting by remember { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    val ask = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        if (granted) { BluetoothLink.permissionGranted(); paired = BluetoothLink.paired(context) }
    }
    // Pairing a device in Android's settings and coming back shows it here.
    androidx.lifecycle.compose.LifecycleResumeEffect(Unit) { allowed = BluetoothLink.allowed(context); paired = BluetoothLink.paired(context); onPauseOrDispose {} }
    Text(stringResource(R.string.bluetooth_over), style = MaterialTheme.typography.titleMedium)
    if (!BluetoothLink.enabled(context)) {
        Text(stringResource(R.string.bluetooth_off_phone), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    if (!allowed) {
        Text(stringResource(R.string.bluetooth_need_permission), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedButton(onClick = { ask.launch(BluetoothLink.permission) }) { Text(stringResource(R.string.bluetooth_allow)) }
        return
    }
    if (paired.isEmpty()) Text(stringResource(R.string.bluetooth_none), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    paired.forEach { device ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.Bluetooth, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Column(Modifier.padding(horizontal = 12.dp).weight(1f)) {
                Text(device.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (failed == device.address) Text(stringResource(R.string.bluetooth_failed, device.name), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            }
            val label = stringResource(R.string.bluetooth_connect_named, device.name)
            FilledTonalButton(onClick = {
                connecting = device.address; failed = null
                ConnectionRepository.launch {
                    val attempt = BluetoothLink.dial(context, device.address)
                    connecting = null
                    if (attempt == null) { failed = device.address; Haptics.play(Haptics.Kind.REJECT) } else { Haptics.play(Haptics.Kind.CONFIRM); onConnected(attempt) }
                }
            }, enabled = state.running && connecting == null, modifier = Modifier.semantics { contentDescription = label }) {
                if (connecting == device.address) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp) else Text(stringResource(R.string.bluetooth_connect))
            }
        }
    }
    TextButton(onClick = { runCatching { context.startActivity(android.content.Intent(android.provider.Settings.ACTION_BLUETOOTH_SETTINGS)) } }) {
        Text(stringResource(R.string.bluetooth_pair_new))
    }
    Text(stringResource(R.string.bluetooth_pair_help), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** "Choose what to share with Pixel 9": one step after adding a device. */
@Composable internal fun ShareSetupDialog(peer: Peer, onDone: (choices: Map<String, Boolean>, mine: Boolean) -> Unit) {
    var mine by rememberSaveable { mutableStateOf(true) }
    var choices by remember { mutableStateOf(trustDefaults(true)) }
    val labels = mapOf("files" to R.string.grant_files, "text" to R.string.grant_text, "battery" to R.string.grant_battery, "clipboard" to R.string.grant_clipboard_setup, "media" to R.string.grant_media, "library" to R.string.grant_library,
        "ring" to R.string.grant_ring)
    AlertDialog(onDismissRequest = { }, title = { Text(stringResource(R.string.setup_title, peer.name)) },
        text = {
            LazyColumn(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                item { Text(stringResource(R.string.setup_whose, peer.name), style = MaterialTheme.typography.titleMedium) }
                item {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(selected = mine, onClick = { mine = true; choices = trustDefaults(true) }, label = { Text(stringResource(R.string.setup_mine)) })
                        FilterChip(selected = !mine, onClick = { mine = false; choices = trustDefaults(false) }, label = { Text(stringResource(R.string.setup_someone_else)) })
                    }
                }
                item { Text(stringResource(R.string.device_settings_device_can, peer.name), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 8.dp)) }
                // Only the everyday grants here; sensitive ones are chosen later in device settings.
                items(PHONE_GRANTS.filter { it in labels }, key = { it }) { feature ->
                    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(choices[feature] == true, role = Role.Checkbox) { choices = choices + (feature to it) }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = choices[feature] == true, onCheckedChange = null)
                        Text(stringResource(labels.getValue(feature)), modifier = Modifier.padding(start = 12.dp))
                    }
                }
                item { Text(stringResource(R.string.setup_sensitive_later), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
        },
        confirmButton = { Button(onClick = { onDone(choices, mine) }) { Text(stringResource(R.string.action_done)) } })
}
