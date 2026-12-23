@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.text.style.TextAlign
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfo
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
 * wider windows (NavigationRail). On phones the device screen is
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
    /** "Finish setup" above the devices, when something important is missing. */
    setupCard: (@Composable () -> Unit)? = null,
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
        // Kept here so Back returns to the same place in the list.
        val listState = androidx.compose.foundation.lazy.rememberLazyListState()
        val type = if (pushed) NavigationSuiteType.None else NavigationSuiteScaffoldDefaults.calculateFromAdaptiveInfo(currentWindowAdaptiveInfo())
        val rail = type == NavigationSuiteType.NavigationRail || type == NavigationSuiteType.NavigationDrawer
        Row(Modifier.fillMaxSize()) {
            if (rail) NavigationRail(containerColor = MaterialTheme.colorScheme.background) {
                Spacer(Modifier.height(12.dp))
                Destination.entries.forEach { item ->
                    NavigationRailItem(selected = destination == item, onClick = { Haptics.play(Haptics.Kind.TICK); onDestination(item) }, icon = { Icon(item.icon, null) }, label = { Text(stringResource(item.label)) },
                        colors = NavigationRailItemDefaults.colors(indicatorColor = MaterialTheme.colorScheme.surfaceVariant, selectedIconColor = MaterialTheme.colorScheme.onSurface, selectedTextColor = MaterialTheme.colorScheme.onSurface))
                }
            }
            Scaffold(
                containerColor = MaterialTheme.colorScheme.background,
                bottomBar = { if (!rail && !pushed) TabBar(Destination.entries, destination, onDestination) },
                topBar = { Column {
                    if (!pushed) AppHeader(state, navigation)
                    state.snapshot.guestUntil?.takeIf { state.running }?.let { until ->
                        val context = androidx.compose.ui.platform.LocalContext.current
                        val endTime = android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(until * 1000))
                        Surface(color = MaterialTheme.colorScheme.tertiaryContainer) {
                            Row(Modifier.fillMaxWidth().then(if (pushed) Modifier.statusBarsPadding() else Modifier).padding(horizontal = 20.dp, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                Icon(Icons.Outlined.Groups, null)
                                Text(stringResource(R.string.guest_banner, endTime), modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                                Button(onClick = { device.command("closeGuestWindow", emptyList()) }, shape = ControlShape) {
                                    Text(stringResource(R.string.guest_stop))
                                }
                            }
                        }
                    } }
                },
                snackbarHost = { SnackbarHost(snackbar) },
            ) { padding ->
                Box(Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
                    // A device slides over the list it came from; tabs cross-fade.
                    val shown = Triple(destination, selectedId.takeIf { pushed }, pushed)
                    AnimatedContent(shown, label = "screen", transitionSpec = { screenChange(motion, initialState.third, targetState.third) }) { (place, open, _) ->
                        val peer = state.snapshot.peers.find { it.id == open }
                        val openGroup = state.snapshot.groups.find { groupSelection(it.id) == open }
                        when (place) {
                            Destination.DEVICES -> when {
                                twoPane -> Row(Modifier.fillMaxSize()) {
                                    DevicesList(state, motion, selectedId, listState, navigation, device, { onSelect(it) }, { newGroup = true }, setupCard, Modifier.width(380.dp))
                                    Box(Modifier.weight(1f)) {
                                        if (selected != null) DeviceScreen(selected, state, motion, onBack = null, callbacks = device)
                                        else if (group != null) GroupScreen(group, state, onBack = null, onGroup = onGroup, paste = device.paste)
                                        else Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) { EmptyCard(Icons.Outlined.Devices, stringResource(R.string.phone_choose_device), stringResource(R.string.phone_nothing_open)) }
                                    }
                                }
                                peer != null -> DeviceScreen(peer, state, motion, onBack = { onSelect(null) }, callbacks = device)
                                openGroup != null -> GroupScreen(openGroup, state, onBack = { onSelect(null) }, onGroup = onGroup, paste = device.paste)
                                else -> DevicesList(state, motion, null, listState, navigation, device, { onSelect(it) }, { newGroup = true }, setupCard, Modifier.fillMaxSize())
                            }
                            Destination.ACTIVITY -> ActivityScreen(state.snapshot, device.activity, device.savedToDownloads)
                            Destination.SETTINGS -> settings()
                        }
                    }
                }
            }
        }
    }
}

/** Opening slides in from the end and closing slides back out; without animations it just changes. */
private fun screenChange(motion: Boolean, from: Boolean, to: Boolean): ContentTransform {
    val slide = tween<androidx.compose.ui.unit.IntOffset>(320, easing = FastOutSlowInEasing)
    return when {
        !motion -> ContentTransform(EnterTransition.None, ExitTransition.None, sizeTransform = null)
        to && !from -> ContentTransform(slideInHorizontally(slide) { it / 5 } + fadeIn(tween(220)), slideOutHorizontally(slide) { -it / 8 } + fadeOut(tween(140)), sizeTransform = null)
        from && !to -> ContentTransform(slideInHorizontally(slide) { -it / 8 } + fadeIn(tween(220)), slideOutHorizontally(slide) { it / 5 } + fadeOut(tween(140)), sizeTransform = null)
        else -> ContentTransform(fadeIn(tween(200)), fadeOut(tween(120)), sizeTransform = null)
    }
}

@Composable private fun DevicesList(state: AppState, motion: Boolean, selectedId: String?, listState: LazyListState, navigation: NavigationCallbacks, device: DeviceCallbacks,
    onSelect: (String) -> Unit, onNewGroup: () -> Unit, setupCard: (@Composable () -> Unit)?, modifier: Modifier) {
    val snapshot = state.snapshot
    val outgoing = state.outgoingConnection
    val requests = snapshot.pairingRequests.filter { !(it.id == outgoing?.receipt?.pairingRequestId && it.peerId == outgoing.receipt.peerId) }
    // Devices you can reach now come first.
    val yours = snapshot.peers.filter { it.paired }.sortedByDescending { it.online && state.running }
    val nearby = snapshot.peers.filter { peer -> !peer.paired && snapshot.pairingRequests.none { it.peerId == peer.id } }
    LazyColumn(modifier, state = listState, contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 22.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item(key = "heading") { ListHeading(state, yours, navigation) }
        if (setupCard != null) item(key = "setup") { setupCard() }
        if (requests.isNotEmpty()) item(key = "requests") {
            Group(stringResource(R.string.phone_pairing_requests), rows = requests.map { request ->
                { shape ->
                    GroupRow(shape, stringResource(R.string.phone_review_request, request.peerName), icon = Icons.Outlined.VerifiedUser, enabled = state.running && outgoing == null,
                        modifier = Modifier.testTag("pairing-request-${request.id}"), onClick = { navigation.onSelectPairingRequest(request.id) })
                }
            })
        }
        if (yours.isEmpty() && state.running) item(key = "empty") { NoDevices(nearby, state) }
        items(yours, key = { it.id }) { peer ->
            DeviceCard(peer, state, motion, peer.id == selectedId, navigation.unread(peer.id), { onSelect(peer.id) }, device, if (motion) Modifier.animateItem() else Modifier)
        }
        if (yours.isNotEmpty()) groupsSection(state, selectedId, onSelect, onNewGroup)
        if (nearby.isNotEmpty()) item(key = "nearby") {
            Group(stringResource(R.string.nearby_title), rows = nearby.map { peer -> { shape -> NearbyRow(peer, shape, state, device) } })
        }
    }
}

/** On every main page: the app, and this phone as others see it; tap that to rename. */
@Composable private fun AppHeader(state: AppState, navigation: NavigationCallbacks) {
    Column(Modifier.background(MaterialTheme.colorScheme.background).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 20.dp, end = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            BrandMark(size = 26.dp)
            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 10.dp).weight(1f))
            TextButton(onClick = navigation.onRename, enabled = state.running, contentPadding = PaddingValues(horizontal = 10.dp), modifier = Modifier.heightIn(min = 48.dp).widthIn(max = 220.dp)) {
                Text(state.snapshot.localDevice.name, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                Spacer(Modifier.width(7.dp))
                Icon(Icons.Outlined.Edit, stringResource(R.string.phone_rename), Modifier.size(15.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        HorizontalDivider()
    }
}

@Composable private fun ListHeading(state: AppState, yours: List<Peer>, navigation: NavigationCallbacks) {
    val connected = yours.count { it.online }
    Column(Modifier.padding(bottom = 8.dp)) {
        Text(stringResource(R.string.nav_devices), style = MaterialTheme.typography.headlineLarge, modifier = Modifier.semantics { heading() })
        Text(when {
            !state.running -> stringResource(R.string.phone_paused)
            connected == 0 -> stringResource(R.string.phone_none_connected)
            else -> pluralStringResource(R.plurals.phone_connected_count, connected, connected)
        }, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 2.dp, bottom = 14.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            if (!state.running) Button(onClick = { navigation.onRunningChange(true) }, shape = ControlShape, modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.phone_turn_on)) }
            else Button(onClick = navigation.onAdd, shape = ControlShape, contentPadding = PaddingValues(start = 16.dp, end = 20.dp), modifier = Modifier.heightIn(min = 48.dp)) {
                Icon(Icons.Outlined.Add, null, Modifier.size(20.dp)); Spacer(Modifier.width(9.dp)); Text(stringResource(R.string.action_add_device))
            }
        }
    }
}

@Composable private fun NoDevices(nearby: List<Peer>, state: AppState) {
    Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface, border = hairline()) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 28.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Radar(nearby, searching = state.running && state.snapshot.discoveryRunning, size = 200.dp)
            Text(stringResource(R.string.devices_empty_title), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 22.dp).semantics { heading() })
            Text(stringResource(R.string.devices_empty_body), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 6.dp).widthIn(max = 380.dp))
        }
    }
}

@Composable private fun NearbyRow(peer: Peer, shape: Shape, state: AppState, device: DeviceCallbacks) {
    val label = stringResource(R.string.nearby_add_named, peer.name, peer.platform)
    // Guest sharing (4.10): one file to a device that's open to anyone nearby, without pairing.
    val guestLabel = stringResource(R.string.guest_send_named, peer.name)
    val context = androidx.compose.ui.platform.LocalContext.current
    val pickGuestFile = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) ConnectionRepository.launch { ConnectionRepository.sendAsGuest(context, peer.address, uri) }
    }
    val reachable = state.running && peer.address.isNotBlank()
    Surface(shape = shape, color = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            DeviceArt(deviceKind(peer), false, size = 36.dp)
            Column(Modifier.padding(horizontal = 12.dp).weight(1f)) {
                Text(peer.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(deviceTypeLabel(peer.deviceType, peer.platform).text(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            IconButton(onClick = { pickGuestFile.launch(arrayOf("*/*")) }, enabled = reachable) { Icon(Icons.Outlined.UploadFile, guestLabel) }
            FilledTonalButton(shape = ControlShape, onClick = { device.command("connect", listOf("address" to peer.address)) }, enabled = reachable && state.outgoingConnection == null,
                modifier = Modifier.semantics { contentDescription = label }) { Text(stringResource(R.string.action_add)) }
        }
    }
}

/** A device, lit up while you can reach it, with the two everyday actions, what it is playing and what is on its way. */
@Composable private fun DeviceCard(peer: Peer, state: AppState, motion: Boolean, selected: Boolean, unread: Int, onOpen: () -> Unit, device: DeviceCallbacks, modifier: Modifier) {
    val online = state.running && peer.online
    val open = stringResource(R.string.phone_open_device, peer.name) + if (unread > 0) ", " + pluralStringResource(R.plurals.device_unread, unread, unread) else ""
    val shape = RoundedCornerShape(Tokens.Radius.card)
    val moving = state.snapshot.transfers.firstOrNull { it.peerId == peer.id && !it.isFinished() && !it.inFolder && it.status in setOf("sending", "receiving") }
    Surface(onClick = { Haptics.play(Haptics.Kind.TAP); onOpen() }, shape = shape, color = MaterialTheme.colorScheme.surface,
        border = hairline(selected),
        modifier = modifier.fillMaxWidth().semantics { contentDescription = open }) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                DeviceArt(deviceKind(peer), online, size = 52.dp)
                Column(Modifier.weight(1f).padding(start = 14.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(peer.name, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                        if (unread > 0) Badge(Modifier.padding(start = 8.dp), containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary) { Text(unread.toString(), Modifier.padding(horizontal = 3.dp)) }
                    }
                    StatusLine(peer.status(state.running).text(), online)
                }
                peer.visibleBattery()?.let { Spacer(Modifier.width(10.dp)); BatteryBadge(it, motion) }
            }
            if (moving != null) Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(moving.fileName, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                TransferBar(moving)
            }
            if (state.running) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CardAction(Icons.Outlined.UploadFile, stringResource(R.string.action_send_files), Modifier.weight(.88f), enabled = !state.sendQueue.active) { device.pickFiles(peer.id) }
                CardAction(Icons.Outlined.ContentPasteGo, stringResource(R.string.action_send_clipboard), Modifier.weight(1.12f), enabled = online) { device.sendClipboard(peer) }
            }
        }
    }
}

@Composable private fun CardAction(icon: ImageVector, label: String, modifier: Modifier, enabled: Boolean, onClick: () -> Unit) {
    val colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.surfaceVariant, contentColor = MaterialTheme.colorScheme.onSurface, disabledContainerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = .45f))
    Button(onClick, modifier.heightIn(min = 48.dp), enabled, RoundedCornerShape(Tokens.Radius.control), colors, contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp)) {
        Icon(icon, null, Modifier.size(18.dp)); Spacer(Modifier.width(7.dp)); Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** One sheet for every way to add a device; Scan code comes first. */
@Composable internal fun AddDeviceSheet(state: AppState, onDismiss: () -> Unit, onScan: () -> Unit, onShowCode: () -> Unit, onBluetoothConnected: (String) -> Unit = {}, onConnect: (String) -> Unit) {
    var otherWays by rememberSaveable { mutableStateOf(false) }
    var address by rememberSaveable { mutableStateOf("") }
    var error by remember { mutableStateOf<UiText?>(null) }
    val nearby = state.snapshot.peers.filter { !it.paired }
    // The default handle is a 32 dp target; the sheet's expand and dismiss actions sit on it.
    // Opens whole: half open, its last controls would be cut off by the edge of the screen.
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), dragHandle = {
        Box(Modifier.width(48.dp), contentAlignment = Alignment.Center) { BottomSheetDefaults.DragHandle() }
    }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text(stringResource(R.string.pairing_title), style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
            Text(stringResource(R.string.phone_scan_help), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            BigButton(stringResource(R.string.action_scan_code), enabled = state.running, icon = Icons.Outlined.QrCodeScanner, onClick = onScan)
            BigButton(stringResource(R.string.action_show_my_code), enabled = state.running, icon = Icons.Outlined.QrCode2, tonal = true, onClick = onShowCode)
            Row(Modifier.padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.nearby_title), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f).semantics { heading() })
                StatusDot(state.snapshot.discoveryRunning); Spacer(Modifier.width(8.dp))
                Text(stringResource(if (state.snapshot.discoveryRunning) R.string.nearby_looking else R.string.nearby_unavailable), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (nearby.isEmpty()) Text(stringResource(R.string.nearby_empty), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            nearby.forEach { peer ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    DeviceArt(deviceKind(peer), true, size = 36.dp)
                    Text(peer.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 12.dp).weight(1f))
                    Button(shape = ControlShape, onClick = { onConnect(peer.address) }, enabled = state.running && peer.address.isNotBlank()) { Text(stringResource(R.string.action_add)) }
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
                Button(shape = ControlShape, onClick = { runCatching { requireManualAddress(address) }.onSuccess(onConnect).onFailure { error = it.toUiText(R.string.error_generic) } },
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
        OutlinedButton(shape = ControlShape, onClick = { ask.launch(BluetoothLink.permission) }) { Text(stringResource(R.string.bluetooth_allow)) }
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
            FilledTonalButton(shape = ControlShape, onClick = {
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
        confirmButton = { Button(shape = ControlShape, onClick = { onDone(choices, mine) }) { Text(stringResource(R.string.action_done)) } })
}
