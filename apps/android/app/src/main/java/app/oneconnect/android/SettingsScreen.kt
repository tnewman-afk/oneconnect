package app.oneconnect.android

import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal class SettingsState(val snapshot: Snapshot, val running: Boolean, val theme: ThemeChoice, val motion: Boolean, val notifications: NotificationOptions, val keepPrivate: Boolean, val localNetwork: Boolean?)
internal class SettingsActions(
    val rename: () -> Unit, val setRunning: (Boolean) -> Unit, val openNotifications: () -> Unit, val setTheme: (ThemeChoice) -> Unit, val setMotion: (Boolean) -> Unit,
    val setNotifications: (NotificationOptions) -> Unit, val copy: (String) -> Unit, val setKeepPrivate: (Boolean) -> Unit, val command: (String, List<Pair<String, String>>) -> Unit,
    val fixLocalNetwork: () -> Unit, val openDevice: (String) -> Unit,
)

/** The same sections, in the same order, as the desktop app; each is one group of rows. */
@Composable internal fun SettingsScreen(state: SettingsState, actions: SettingsActions, setup: SetupController?, onOpenSetup: () -> Unit) {
    val context = LocalContext.current
    val snapshot = state.snapshot
    val running = state.running
    val addresses = localAddresses(snapshot.localDevice.port)
    val rows = PaddingValues(start = 20.dp, end = 20.dp, top = 22.dp, bottom = 32.dp)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = rows, verticalArrangement = Arrangement.spacedBy(18.dp)) {
        item(key = "title") { Text(stringResource(R.string.nav_settings), style = MaterialTheme.typography.headlineLarge, modifier = Modifier.semantics { heading() }) }

        item(key = "phone") {
            Group(null, rows = listOfNotNull(
                { shape -> GroupRow(shape, snapshot.localDevice.name, help = stringResource(R.string.phone_rename), icon = Icons.Outlined.Smartphone, onClick = actions.rename) },
                setup?.let { { shape: Shape ->
                    val left = it.essentialsLeft
                    GroupRow(shape, stringResource(R.string.phone_setup_title), icon = Icons.Outlined.Bolt, onClick = onOpenSetup,
                        help = if (left == 0) stringResource(R.string.phone_setup_ready) else pluralStringResource(R.plurals.phone_setup_left, left, left))
                } },
            ))
        }

        item(key = "connections") { ConnectionRows(state, actions, setup) }

        item(key = "files") {
            var folders by remember { mutableStateOf(PhoneFolders.folders(context)) }
            val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
                if (tree != null) { PhoneFolders.add(context, tree); folders = PhoneFolders.folders(context) }
            }
            val shared = folders.map { tree ->
                val row: @Composable (Shape) -> Unit = { shape ->
                    val name = remember(tree) { PhoneFolders.name(context, tree) }
                    val label = stringResource(R.string.phone_folders_remove, name)
                    GroupRow(shape, name, icon = Icons.Outlined.Folder, trailing = {
                        IconButton(onClick = { PhoneFolders.remove(context, tree); folders = PhoneFolders.folders(context) }) { Icon(Icons.Outlined.Close, label) }
                    })
                }
                row
            }
            Group(stringResource(R.string.phone_received_files), rows = listOf<@Composable (Shape) -> Unit>(
                { shape -> SwitchRow(shape, stringResource(R.string.phone_keep_private), stringResource(R.string.phone_keep_private_help), state.keepPrivate, Icons.Outlined.FolderOff, onChange = actions.setKeepPrivate) },
            ) + shared + { shape -> GroupRow(shape, stringResource(R.string.phone_folders_add), help = stringResource(R.string.phone_folders_help), icon = Icons.Outlined.CreateNewFolder, onClick = { pick.launch(null) }) })
        }

        item(key = "history") {
            Group(stringResource(R.string.settings_history), rows = listOf(
                { shape ->
                    GroupRow(shape, stringResource(R.string.settings_history_keep), help = stringResource(R.string.settings_history_help), icon = Icons.Outlined.History, below = {
                        val options = listOf(0, 7, 30).map { days -> days to if (days == 0) stringResource(R.string.choice_until_restart) else pluralStringResource(R.plurals.choice_days, days, days) }
                        Choices(options, snapshot.historyRetentionDays, running, Modifier.padding(top = 8.dp)) { days -> actions.command("setHistoryRetention", listOf("days" to days.toString())) }
                    })
                },
                { shape -> GroupRow(shape, stringResource(R.string.settings_clear_history), icon = Icons.Outlined.DeleteSweep, enabled = running, chevron = false, onClick = { actions.command("clearHistory", emptyList()) }) },
            ))
        }

        item(key = "notifications") { NotificationRows(state, actions) }

        item(key = "appearance") {
            Group(stringResource(R.string.settings_appearance), rows = listOfNotNull(
                { shape ->
                    val label = stringResource(R.string.settings_theme)
                    GroupRow(shape, label, icon = Icons.Outlined.Palette, below = {
                        Choices(listOf(ThemeChoice.DARK to stringResource(R.string.choice_dark), ThemeChoice.LIGHT to stringResource(R.string.choice_light), ThemeChoice.SYSTEM to stringResource(R.string.choice_match_system)),
                            state.theme, modifier = Modifier.padding(top = 8.dp).semantics { contentDescription = label }, onSelect = actions.setTheme)
                    })
                },
                { shape -> SwitchRow(shape, stringResource(R.string.phone_animations), stringResource(R.string.phone_animations_help), state.motion, Icons.Outlined.Animation, onChange = actions.setMotion) },
            ))
        }

        item(key = "privacy") {
            val paired = snapshot.peers.filter { it.paired }
            Group(stringResource(R.string.settings_privacy), rows = if (paired.isEmpty()) listOf({ shape -> GroupRow(shape, stringResource(R.string.settings_privacy_empty), icon = Icons.Outlined.Shield) })
                else paired.map { peer -> { shape -> AccessRow(peer, shape) { actions.openDevice(peer.id) } } })
        }

        item(key = "help") {
            Group(stringResource(R.string.help_connection_help), rows = listOf(
                { shape -> ConnectionChecks(shape, snapshot, running, addresses, state.localNetwork, actions.fixLocalNetwork) },
                { shape ->
                    GroupRow(shape, stringResource(R.string.pairing_by_address), help = when {
                        !running -> stringResource(R.string.phone_resume_addresses)
                        addresses.isEmpty() -> stringResource(R.string.phone_network_hint)
                        else -> stringResource(R.string.phone_addresses_help)
                    }, icon = Icons.Outlined.Lan, below = if (!running) null else {
                        { Column { addresses.forEach { address ->
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(address, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 38.dp).weight(1f))
                                IconButton(onClick = { actions.copy(address) }) { Icon(Icons.Outlined.ContentCopy, stringResource(R.string.action_copy_named, address)) }
                            }
                        } } }
                    })
                },
            ))
        }
        item(key = "version") {
            Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                BrandMark(size = 18.dp); Spacer(Modifier.width(10.dp))
                Text(stringResource(R.string.phone_version), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable private fun ConnectionRows(state: SettingsState, actions: SettingsActions, setup: SetupController?) {
    val context = LocalContext.current
    val open = state.snapshot.guestUntil != null
    var bluetooth by remember { mutableStateOf(BluetoothLink.enabled(context)) }
    var dualLinks by remember { mutableStateOf(BluetoothLink.dualLinks(context)) }
    var onBoot by remember { mutableStateOf(StartOnBoot.enabled(context)) }
    var tile by remember { mutableStateOf(PowerOff.tileAdded(context)) }
    val scope = rememberCoroutineScope()
    var keep by remember { mutableStateOf(HelperFeatures.keepsRunning(context)) }
    var copies by remember { mutableStateOf(HelperFeatures.enabled(context)) }
    val shizuku by ShizukuLink.state.collectAsStateWithLifecycle()
    val askBluetooth = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) BluetoothLink.permissionGranted() else { BluetoothLink.setEnabled(context, false); bluetooth = false }
    }
    Group(stringResource(R.string.settings_connections), rows = listOfNotNull(
        { shape -> SwitchRow(shape, stringResource(R.string.phone_pause_connections), stringResource(R.string.phone_pause_help), !state.running, Icons.Outlined.PowerSettingsNew) { actions.setRunning(!it) } },
        if (setup == null || tile) null else { shape: Shape ->
            GroupRow(shape, stringResource(if (Maker.current == Maker.XIAOMI) R.string.phone_tile_add_xiaomi else R.string.phone_tile_add), help = stringResource(R.string.phone_tile_help), icon = Icons.Outlined.ToggleOn, onClick = {
                scope.launch { if (!PowerOff.addTile(context)) android.widget.Toast.makeText(context, R.string.phone_tile_manual, android.widget.Toast.LENGTH_LONG).show(); tile = PowerOff.tileAdded(context) }
            })
        },
        { shape -> SwitchRow(shape, stringResource(R.string.phone_start_on_boot), stringResource(R.string.phone_start_on_boot_help), onBoot, Icons.Outlined.RestartAlt) { StartOnBoot.setEnabled(context, it); onBoot = it } },
        { shape -> SwitchRow(shape, stringResource(R.string.bluetooth_title), stringResource(R.string.bluetooth_help), bluetooth, Icons.Outlined.Bluetooth) { on ->
            BluetoothLink.setEnabled(context, on); bluetooth = on
            if (on && !BluetoothLink.allowed(context)) askBluetooth.launch(BluetoothLink.permission)
        } },
        // Both links at once, so Bluetooth takes over the moment Wi-Fi drops.
        { shape -> SwitchRow(shape, stringResource(R.string.bluetooth_dual), stringResource(R.string.bluetooth_dual_help), bluetooth && dualLinks, Icons.Outlined.SyncAlt, enabled = bluetooth) { BluetoothLink.setDualLinks(context, it); dualLinks = it } },
        if (setup == null || shizuku != ShizukuLink.State.READY) null else { shape: Shape ->
            SwitchRow(shape, stringResource(R.string.shizuku_keep_title), stringResource(R.string.shizuku_keep_help), keep, Icons.Outlined.Autorenew) { HelperFeatures.setKeepRunning(context, it); keep = it }
        },
        if (setup == null || shizuku != ShizukuLink.State.READY) null else { shape: Shape ->
            SwitchRow(shape, stringResource(R.string.shizuku_clipboard_title), stringResource(R.string.shizuku_clipboard_help), copies, Icons.Outlined.ContentPasteGo) { HelperFeatures.setEnabled(context, it); copies = it }
        },
        // Guest sharing (guest.rs): ten minutes in which devices that aren't paired may offer files.
        { shape -> GroupRow(shape, stringResource(R.string.guest_title), help = stringResource(R.string.guest_help), icon = Icons.Outlined.Groups, below = {
            FilledTonalButton(shape = ControlShape, onClick = { actions.command(if (open) "closeGuestWindow" else "openGuestWindow", emptyList()) }, enabled = state.running, modifier = Modifier.padding(start = 38.dp, top = 6.dp)) { Text(stringResource(if (open) R.string.guest_stop else R.string.guest_open)) }
        }) },
    ))
}

@Composable private fun NotificationRows(state: SettingsState, actions: SettingsActions) {
    val options = state.notifications
    val set = actions.setNotifications
    Group(stringResource(R.string.settings_notifications), rows = listOfNotNull(
        { shape -> GroupRow(shape, stringResource(R.string.phone_alerts), help = stringResource(R.string.phone_alerts_help), icon = Icons.Outlined.NotificationsNone, onClick = actions.openNotifications) },
        { shape -> SwitchRow(shape, stringResource(R.string.phone_media_controls), stringResource(R.string.phone_media_controls_help), options.media, Icons.Outlined.PlayCircle) { set(options.copy(media = it)) } },
        { shape ->
            GroupRow(shape, stringResource(R.string.phone_media_device), icon = Icons.Outlined.Speaker, below = {
                Choices(listOf("" to stringResource(R.string.phone_automatic)) + state.snapshot.peers.filter { it.paired }.map { it.id to it.name }, options.mediaPeerId, options.media, Modifier.padding(top = 8.dp)) { set(options.copy(mediaPeerId = it)) }
            })
        },
        { shape -> SwitchRow(shape, stringResource(R.string.phone_transfer_progress), stringResource(R.string.phone_transfer_progress_help), options.transfers, Icons.Outlined.Downloading) { set(options.copy(transfers = it)) } },
        { shape -> SwitchRow(shape, stringResource(R.string.phone_live_updates), stringResource(R.string.phone_live_updates_help), options.liveUpdates, Icons.Outlined.Update) { set(options.copy(liveUpdates = it)) } },
        if (!XiaomiIsland.supported) null else { shape: Shape -> SwitchRow(shape, stringResource(R.string.phone_xiaomi_island), stringResource(R.string.phone_xiaomi_island_help), options.xiaomiIsland, Icons.Outlined.SmartButton) { set(options.copy(xiaomiIsland = it)) } },
        { shape -> SwitchRow(shape, stringResource(R.string.phone_details), stringResource(R.string.phone_details_help), options.showDetails, Icons.Outlined.Visibility) { set(options.copy(showDetails = it)) } },
    ))
}

/** This phone's addresses, read again when the network changes rather than on a timer. */
@Composable private fun localAddresses(port: Int): List<String> {
    val context = LocalContext.current
    var changes by remember { mutableIntStateOf(0) }
    DisposableEffect(Unit) {
        val connectivity = context.getSystemService(android.net.ConnectivityManager::class.java)
        val callback = object : android.net.ConnectivityManager.NetworkCallback() {
            override fun onLinkPropertiesChanged(network: android.net.Network, properties: android.net.LinkProperties) { changes++ }
            override fun onLost(network: android.net.Network) { changes++ }
        }
        val registered = runCatching { connectivity?.registerDefaultNetworkCallback(callback) }.isSuccess
        onDispose { if (registered) runCatching { connectivity?.unregisterNetworkCallback(callback) } }
    }
    return produceState<List<String>>(emptyList(), port, changes) { value = withContext(Dispatchers.IO) { localEndpoints(port) } }.value
}

private val ACCESS = mapOf("files" to R.string.access_files, "text" to R.string.access_text, "battery" to R.string.access_battery, "clipboard" to R.string.access_clipboard, "media" to R.string.access_media, "library" to R.string.access_library,
    "ring" to R.string.access_ring, "lock" to R.string.access_lock, "awake" to R.string.access_awake, "open" to R.string.access_open, "status" to R.string.access_status,
    "notifications" to R.string.access_notifications, "photos" to R.string.access_photos, "input" to R.string.access_input, "commands" to R.string.access_commands)

/** One line per device: what it can do on this phone. */
@Composable private fun AccessRow(peer: Peer, shape: Shape, onOpen: () -> Unit) {
    val allowed = FEATURES.filter { peer.permissions.allows(it) }.map { stringResource(ACCESS.getValue(it)) }
    GroupRow(shape, peer.name, help = if (allowed.isEmpty()) stringResource(R.string.access_nothing, peer.name) else stringResource(R.string.access_summary, peer.name, allowed.joinToString(", ")),
        icon = deviceIcon(peer), onClick = onOpen)
}

/** Real checks with a plain explanation and, where Android allows, a fix. */
@Composable private fun ConnectionChecks(shape: Shape, snapshot: Snapshot, running: Boolean, addresses: List<String>, localNetwork: Boolean?, onFixLocalNetwork: () -> Unit) {
    val context = LocalContext.current
    var unrestricted by remember { mutableStateOf(PhoneSetup.state(context, SetupItem.BATTERY) == SetupState.DONE) }
    androidx.lifecycle.compose.LifecycleResumeEffect(Unit) { unrestricted = PhoneSetup.state(context, SetupItem.BATTERY) == SetupState.DONE; onPauseOrDispose {} }
    @Composable fun Check(ok: Boolean, title: String, detail: String, fix: (() -> Unit)? = null) {
        Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(if (ok) Icons.Outlined.CheckCircle else Icons.Outlined.ErrorOutline, null, tint = if (ok) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error)
            Column(Modifier.weight(1f).padding(start = 14.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (fix != null) FilledTonalButton(shape = ControlShape, onClick = fix) { Text(stringResource(R.string.action_fix)) }
        }
    }
    Surface(shape = shape, color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            Check(running, stringResource(R.string.checks_service), stringResource(if (running) R.string.checks_service_ok else R.string.phone_service_paused))
            Check(addresses.isNotEmpty(), stringResource(R.string.checks_network),
                if (addresses.isNotEmpty()) stringResource(R.string.checks_network_ok, addresses.joinToString(", ")) else stringResource(R.string.checks_network_problem))
            Check(snapshot.discoveryRunning, stringResource(R.string.checks_discovery), stringResource(if (snapshot.discoveryRunning) R.string.checks_discovery_ok else R.string.checks_discovery_problem))
            if (localNetwork != null) Check(localNetwork, stringResource(R.string.phone_local_network),
                stringResource(if (localNetwork) R.string.phone_local_network_allowed else R.string.phone_local_network_denied), onFixLocalNetwork.takeIf { !localNetwork })
            Check(unrestricted, stringResource(R.string.phone_battery_optimised), stringResource(if (unrestricted) R.string.phone_battery_optimised_off else R.string.phone_battery_optimised_on),
                if (unrestricted) null else ({ PhoneSetup.openSettings(context, SetupItem.BATTERY) }))
        }
    }
}
