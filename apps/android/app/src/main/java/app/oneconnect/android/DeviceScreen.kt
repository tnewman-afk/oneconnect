@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.oneconnect.android

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Everything a device screen can ask the activity to do. */
class DeviceCallbacks(
    val command: (String, List<Pair<String, String>>) -> Unit,
    val sendText: (peerId: String, text: String, kind: String) -> Unit,
    val pickFiles: (peerId: String) -> Unit,
    val sendClipboard: (Peer) -> Unit,
    val paste: () -> String,
    val cancelQueue: () -> Unit,
    val publish: (photos: Boolean) -> Unit,
    val activity: ActivityActions,
    val savedToDownloads: (Transfer) -> Boolean,
)

private enum class Section { ACTIVITY, FILES, PHOTOS, MEDIA, FOLDERS, TOUCHPAD, PRESENTER, PEN, SETTINGS }

/**
 * The device screen pushed over the device list: header, quick actions,
 * Activity with this device and a composer. Settings sit behind the gear.
 */
@Composable internal fun DeviceScreen(peer: Peer, state: AppState, motion: Boolean, onBack: (() -> Unit)?, callbacks: DeviceCallbacks) {
    var section by rememberSaveable(peer.id) { mutableStateOf(Section.ACTIVITY) }
    BackHandler(enabled = section != Section.ACTIVITY) { section = Section.ACTIVITY }
    val back = if (section != Section.ACTIVITY) ({ section = Section.ACTIVITY }) else onBack
    val online = state.running && peer.paired && peer.online
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        topBar = {
            TopAppBar(
                navigationIcon = { back?.let { IconButton(onClick = it) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, stringResource(R.string.action_back)) } } },
                title = {
                    Column {
                        Text(if (section == Section.SETTINGS) stringResource(R.string.device_settings_named, peer.name) else peer.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(peer.status(state.running).text(), style = MaterialTheme.typography.bodyMedium, color = if (online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                },
                actions = { if (section != Section.SETTINGS) IconButton(onClick = { section = Section.SETTINGS }) { Icon(Icons.Outlined.Settings, stringResource(R.string.device_settings_named, peer.name)) } },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        bottomBar = {
            // Text and links wait for an offline device; files need it connected.
            if (section == Section.ACTIVITY && peer.paired) Composer(peer, state.running, state.sendQueue.active,
                onOpen = if (online && peer.supports("open") && peer.allows("open") == true) { url -> callbacks.command("openOnDevice", listOf("peerId" to peer.id, "url" to url)) } else null,
                onSend = { text, kind -> callbacks.sendText(peer.id, text, kind) }, onFiles = { callbacks.pickFiles(peer.id) }, onPaste = callbacks.paste,
                modifier = Modifier.navigationBarsPadding().imePadding().padding(12.dp))
        },
    ) { padding ->
        Box(Modifier.padding(padding)) {
            when (section) {
                Section.ACTIVITY -> DeviceActivity(peer, state, motion, online, callbacks) { section = it }
                Section.FILES, Section.PHOTOS -> LibraryPage(peer, state, section == Section.PHOTOS, callbacks.command, callbacks.publish)
                Section.MEDIA -> MediaPage(peer, state, callbacks.command)
                Section.FOLDERS -> FoldersPage(peer, state)
                Section.TOUCHPAD -> TouchpadPage(peer, state)
                Section.PRESENTER -> PresenterPage(peer, state)
                Section.PEN -> PenPage(peer, state)
                Section.SETTINGS -> DeviceSettingsScreen(peer, state, motion, callbacks.command, onForgotten = { onBack?.invoke() })
            }
        }
    }
}

private data class QuickAction(val icon: ImageVector, val label: String, val enabled: Boolean, val onClick: () -> Unit)

@Composable private fun DeviceActivity(peer: Peer, state: AppState, motion: Boolean, online: Boolean, callbacks: DeviceCallbacks, onSection: (Section) -> Unit) {
    val offline = stringResource(R.string.device_offline_reason, peer.name)
    var confirming by remember { mutableStateOf<PcCommand?>(null) }
    val context = androidx.compose.ui.platform.LocalContext.current
    val pickFolder = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) ConnectionRepository.launch { ConnectionRepository.sendFolder(context, peer.id, tree) }
    }
    val actions = buildList {
        add(QuickAction(Icons.Outlined.UploadFile, stringResource(R.string.action_send_files), state.running && peer.paired && !state.sendQueue.active) { callbacks.pickFiles(peer.id) })
        // A device that takes folders gets a whole one, with its structure.
        if (peer.capabilities?.containsKey("files.folders") == true) add(QuickAction(Icons.Outlined.DriveFolderUpload, stringResource(R.string.action_send_folder), online) { pickFolder.launch(null) })
        add(QuickAction(Icons.Outlined.ContentPasteGo, stringResource(R.string.action_send_clipboard), online) { callbacks.sendClipboard(peer) })
        if (peer.allows("media") != false) add(QuickAction(Icons.Outlined.PlayCircle, stringResource(R.string.tab_media), online) { onSection(Section.MEDIA) })
        if (peer.allows("library") != false) {
            add(QuickAction(Icons.Outlined.FolderOpen, stringResource(R.string.tab_browse_files), online) { onSection(Section.FILES) })
            add(QuickAction(Icons.Outlined.PhotoLibrary, stringResource(R.string.tab_photos), online) { onSection(Section.PHOTOS) })
        }
        add(QuickAction(Icons.Outlined.NetworkCheck, stringResource(R.string.action_test_connection), online) { callbacks.command("testConnection", listOf("peerId" to peer.id)) })
        // Ring, Lock and Keep awake appear once the device can do them and allows this phone.
        fun running(kind: String) = state.snapshot.actions.any { !it.incoming && it.peerId == peer.id && it.kind == kind && it.error == null }
        fun act(kind: String, active: Boolean) = callbacks.command("requestAction", listOf("peerId" to peer.id, "kind" to kind, "active" to active.toString()))
        if (peer.supports("ring") && peer.allows("ring") == true) {
            val ringing = running("ring")
            add(QuickAction(Icons.Outlined.NotificationsActive, stringResource(if (ringing) R.string.action_stop_ringing else R.string.action_ring), online) { act("ring", !ringing) })
        }
        if (peer.supports("lock") && peer.allows("lock") == true) add(QuickAction(Icons.Outlined.Lock, stringResource(R.string.action_lock), online) { act("lock", true) })
        if (peer.supports("awake") && peer.allows("awake") == true) {
            val awake = running("awake")
            add(QuickAction(Icons.Outlined.Coffee, stringResource(if (awake) R.string.action_let_sleep else R.string.action_keep_awake), online) { act("awake", !awake) })
        }
        if (peer.supports("input") && peer.allows("input") == true) {
            add(QuickAction(Icons.Outlined.TouchApp, stringResource(R.string.tab_touchpad), online) { onSection(Section.TOUCHPAD) })
            add(QuickAction(Icons.Outlined.Slideshow, stringResource(R.string.tab_presenter), online) { onSection(Section.PRESENTER) })
            // A PC that takes pen input (4.6): this tablet becomes its drawing tablet.
            if (peer.capabilities?.containsKey("pen") == true && peer.platform != "android") add(QuickAction(Icons.Outlined.Draw, stringResource(R.string.pen_title), online) { onSection(Section.PEN) })
        }
        if (state.snapshot.channel(peer.id, "folders", "roots") != null && peer.allows("library") == true)
            add(QuickAction(Icons.Outlined.FolderShared, stringResource(R.string.folders_title), online) { onSection(Section.FOLDERS) })
        if (peer.supports("commands") && peer.allows("commands") == true) {
            // Lock is already here when the PC allows it as an action.
            val lockShown = peer.supports("lock") && peer.allows("lock") == true
            state.snapshot.pcCommands(peer.id).filterNot { it.id == "lock" && lockShown }.forEach { command ->
                add(QuickAction(commandIcon(command.id), commandLabel(state.snapshot, peer.id, command.id).text(), online) {
                    if (command.confirm) confirming = command else channelSend(peer, "commands", "run", buildJsonObject { put("id", command.id) })
                })
            }
        }
    }
    ConfirmCommand(peer, state, confirming) { confirming = null }
    val refused = state.snapshot.actions.firstOrNull { !it.incoming && it.peerId == peer.id && it.error != null }
    val entries = state.snapshot.activity(peer.id)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 20.dp, end = 20.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        peer.visibleBattery()?.let { battery -> item { BatteryBadge(battery, motion) } }
        if (peer.paired) item {
            // Rows of three at thumb height; unavailable actions stay visible and say why.
            LazyVerticalGrid(GridCells.Fixed(3), Modifier.heightIn(max = (((actions.size + 2) / 3) * 92).dp), userScrollEnabled = false,
                horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items(actions, key = { it.label }) { action ->
                    Surface(onClick = { Haptics.play(Haptics.Kind.TAP); action.onClick() }, enabled = action.enabled, shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface,
                        modifier = Modifier.heightIn(min = 76.dp).semantics { if (!action.enabled) stateDescription = offline }) {
                        Column(Modifier.padding(10.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically)) {
                            Icon(action.icon, null, tint = if (action.enabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(action.label, style = MaterialTheme.typography.labelLarge, maxLines = 2, overflow = TextOverflow.Ellipsis,
                                color = if (action.enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
        refused?.error?.let { reason -> item { Text(stringResource(R.string.device_action_refused, peer.name, reason), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium) } }
        if (!peer.paired) item {
            Button(onClick = { callbacks.command("connect", listOf("address" to peer.address)) }, enabled = state.running && peer.address.isNotBlank(), modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.action_add)) }
        }
        if (peer.paired && !online && state.running) item {
            Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(stringResource(R.string.offline_title, peer.name), style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
                    if (peer.presence == "paused") Text(stringResource(R.string.offline_paused, peer.name), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(stringResource(R.string.offline_running, peer.name), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(stringResource(R.string.offline_network), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(stringResource(R.string.files_send_later_hint), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    OutlinedButton(onClick = { callbacks.command("connect", listOf("address" to peer.address)) }, enabled = peer.address.isNotBlank()) { Text(stringResource(R.string.action_try_again)) }
                }
            }
        }
        val queue = state.sendQueue
        if (queue.files.firstOrNull()?.peerId == peer.id && queue.files.isNotEmpty()) item {
            Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.secondaryContainer) {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(if (queue.cancelling) stringResource(R.string.phone_queue_stopping) else pluralStringResource(R.plurals.phone_queue_sending, queue.files.size, queue.files.size), style = MaterialTheme.typography.titleMedium)
                        if (queue.active && queue.files.any { it.status == "waiting_device" }) Text(stringResource(R.string.transfer_waiting_for, peer.name))
                        Text(queue.receipt().text(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        if (queue.active) Text(stringResource(R.string.phone_queue_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    if (queue.active) TextButton(onClick = callbacks.cancelQueue, enabled = !queue.cancelling) { Text(stringResource(R.string.phone_queue_stop)) }
                }
            }
        }
        if (entries.isEmpty()) item { EmptyCard(Icons.Outlined.History, stringResource(R.string.activity_empty_title), stringResource(R.string.activity_empty_device, peer.name)) }
        activityItems(entries, state.snapshot.peers, showPeer = false, callbacks.activity, callbacks.savedToDownloads)
    }
}

private val GRANT_LABELS = mapOf("files" to R.string.grant_files, "text" to R.string.grant_text, "battery" to R.string.grant_battery, "clipboard" to R.string.grant_clipboard, "media" to R.string.grant_media, "library" to R.string.grant_library,
    "ring" to R.string.grant_ring, "lock" to R.string.grant_lock, "awake" to R.string.grant_awake, "open" to R.string.grant_open, "status" to R.string.grant_status,
    "notifications" to R.string.grant_notifications, "photos" to R.string.grant_photos, "input" to R.string.grant_type_here, "commands" to R.string.grant_commands)
private val YOU_CAN = mapOf("files" to R.string.you_can_files, "text" to R.string.you_can_text, "battery" to R.string.you_can_battery, "clipboard" to R.string.you_can_clipboard, "media" to R.string.you_can_media, "library" to R.string.you_can_library,
    "ring" to R.string.you_can_ring, "lock" to R.string.you_can_lock, "awake" to R.string.you_can_awake, "open" to R.string.you_can_open, "status" to R.string.you_can_status,
    "notifications" to R.string.you_can_notifications, "photos" to R.string.you_can_photos, "input" to R.string.you_can_input, "commands" to R.string.you_can_commands)

/** "Pixel 9 can…" (you control) and "You can…" (it controls), connection and Forget. */
@Composable internal fun DeviceSettingsScreen(peer: Peer, state: AppState, motion: Boolean, onCommand: (String, List<Pair<String, String>>) -> Unit, onForgotten: () -> Unit) {
    var forget by remember { mutableStateOf(false) }
    val editable = state.running
    val online = state.running && peer.paired && peer.online
    val requests = state.snapshot.grantRequests.filter { it.peerId == peer.id && it.feature in FEATURES }
    val context = androidx.compose.ui.platform.LocalContext.current
    // Notification and photo sharing need Android's own permission as well as this device's.
    var listenerAccess by remember { mutableStateOf(PhoneListener.hasAccess(context)) }
    var muted by remember { mutableStateOf(PhoneListener.mutedApps(context)) }
    // Typing from a PC needs the OneConnect keyboard turned on in Android's settings.
    fun keyboardOn() = context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)?.enabledInputMethodList?.any { it.packageName == context.packageName } == true
    var keyboardEnabled by remember { mutableStateOf(keyboardOn()) }
    // Remote control is an accessibility service; Play asks for a clear disclosure before sending people to turn it on.
    var remoteEnabled by remember { mutableStateOf(RemoteControl.enabled(context)) }
    var remoteDisclosure by remember { mutableStateOf(false) }
    LifecycleResumeEffect(Unit) { listenerAccess = PhoneListener.hasAccess(context); muted = PhoneListener.mutedApps(context); keyboardEnabled = keyboardOn(); remoteEnabled = RemoteControl.enabled(context); onPauseOrDispose {} }
    if (remoteDisclosure) AlertDialog(
        onDismissRequest = { remoteDisclosure = false },
        title = { Text(stringResource(R.string.remote_disclosure_title)) },
        text = { Text(stringResource(R.string.remote_disclosure_body)) },
        confirmButton = { TextButton(onClick = { remoteDisclosure = false; context.startActivity(android.content.Intent(android.provider.Settings.ACTION_ACCESSIBILITY_SETTINGS)) }) { Text(stringResource(R.string.remote_disclosure_agree)) } },
        dismissButton = { TextButton(onClick = { remoteDisclosure = false }) { Text(stringResource(R.string.action_not_now)) } },
    )
    val photoPermission = if (android.os.Build.VERSION.SDK_INT >= 33) android.Manifest.permission.READ_MEDIA_IMAGES else android.Manifest.permission.READ_EXTERNAL_STORAGE
    val askPhotos = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) {}
    // Contact names for numbers in calls and texts are optional.
    var contacts by remember { mutableStateOf(Telephony.canReadContacts(context)) }
    val askContacts = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { contacts = it }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        requests.forEach { request ->
            item(key = "ask-${request.id}") {
                Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.secondaryContainer) {
                    Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.ask_incoming, peer.name, stringResource(GRANT_LABELS.getValue(request.feature)).lowercase()), style = MaterialTheme.typography.titleMedium)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(onClick = {
                                onCommand("setPermission", listOf("peerId" to peer.id, "permission" to request.feature, "value" to "allow"))
                                onCommand("dismissGrantRequest", listOf("requestId" to request.id))
                            }) { Text(stringResource(R.string.action_allow)) }
                            TextButton(onClick = { onCommand("dismissGrantRequest", listOf("requestId" to request.id)) }) { Text(stringResource(R.string.action_not_now)) }
                        }
                    }
                }
            }
        }
        item { SectionTitle(stringResource(R.string.device_settings_device_can, peer.name)) }
        item(key = "can-files-mode") {
            val current = when { !peer.permissions.receiveFiles -> "block"; peer.permissions.askFiles -> "ask"; else -> "allow" }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(stringResource(R.string.grant_files), style = MaterialTheme.typography.titleMedium)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("allow" to R.string.grant_files_auto, "ask" to R.string.grant_files_ask, "block" to R.string.grant_files_block).forEach { (value, label) ->
                        FilterChip(selected = current == value, enabled = editable, onClick = { onCommand("setPermission", listOf("peerId" to peer.id, "permission" to "files", "value" to value)) }, label = { Text(stringResource(label)) })
                    }
                }
            }
        }
        PHONE_GRANTS.filter { it != "files" }.forEach { feature ->
            item(key = "can-$feature") {
                DevicePermissionToggle(stringResource(GRANT_LABELS.getValue(feature)), peer.permissions.allows(feature), editable, motion) { allow ->
                    onCommand("setPermission", listOf("peerId" to peer.id, "permission" to feature, "value" to if (allow) "allow" else "block"))
                    if (allow && feature == "notifications" && !listenerAccess) context.startActivity(android.content.Intent(android.provider.Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                    if (allow && feature == "photos" && context.checkSelfPermission(photoPermission) != android.content.pm.PackageManager.PERMISSION_GRANTED) askPhotos.launch(photoPermission)
                }
            }
            if (feature == "input" && peer.permissions.remoteInput && !keyboardEnabled) item(key = "access-keyboard") {
                AccessRow(stringResource(R.string.keyboard_setup), stringResource(R.string.keyboard_setup_help)) {
                    context.startActivity(android.content.Intent(android.provider.Settings.ACTION_INPUT_METHOD_SETTINGS))
                }
            }
            if (feature == "input" && peer.permissions.remoteInput && !remoteEnabled) item(key = "access-remote") {
                AccessRow(stringResource(R.string.remote_setup), stringResource(R.string.remote_setup_help, peer.name)) { remoteDisclosure = true }
            }
            if (feature == "notifications" && peer.permissions.shareNotifications && !listenerAccess) item(key = "access-notifications") {
                AccessRow(stringResource(R.string.notifications_access), stringResource(R.string.notifications_access_help)) {
                    context.startActivity(android.content.Intent(android.provider.Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                }
            }
            if (feature == "notifications" && peer.permissions.shareNotifications && listenerAccess && !contacts) item(key = "access-contacts") {
                AccessRow(stringResource(R.string.contacts_access), stringResource(R.string.contacts_access_help)) { askContacts.launch(android.Manifest.permission.READ_CONTACTS) }
            }
            if (feature == "notifications" && peer.permissions.shareNotifications) muted.sorted().forEach { app ->
                item(key = "muted-$app") {
                    val label = remember(app) { runCatching { context.packageManager.getApplicationLabel(context.packageManager.getApplicationInfo(app, 0)).toString() }.getOrDefault(app) }
                    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.notifications_muted) + " · " + label, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
                        TextButton(onClick = { PhoneListener.setMuted(context, app, false); muted = PhoneListener.mutedApps(context) }) { Text(stringResource(R.string.notifications_unmute, label)) }
                    }
                }
            }
            if (feature == "photos" && peer.permissions.sharePhotos && context.checkSelfPermission(photoPermission) != android.content.pm.PackageManager.PERMISSION_GRANTED) item(key = "access-photos") {
                AccessRow(stringResource(R.string.photos_access), stringResource(R.string.photos_access_help)) { askPhotos.launch(photoPermission) }
            }
        }
        item(key = "screenshots") {
            DevicePermissionToggle(stringResource(R.string.device_settings_send_screenshots), peer.permissions.sendScreenshots, editable, motion) { allow ->
                onCommand("setPermission", listOf("peerId" to peer.id, "permission" to "screenshots", "value" to if (allow) "allow" else "block"))
                if (allow && context.checkSelfPermission(photoPermission) != android.content.pm.PackageManager.PERMISSION_GRANTED) askPhotos.launch(photoPermission)
            }
        }
        item { Text(stringResource(R.string.grant_off_note), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        item { SectionTitle(stringResource(R.string.device_settings_you_can)) }
        if (peer.grantsFromPeer == null) item { Text(stringResource(R.string.device_settings_you_can_unknown, peer.name), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        else FEATURES.filter { peer.supports(it) }.forEach { feature ->
            item(key = "you-$feature") {
                val allowed = peer.allows(feature) == true
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (allowed) Icons.Outlined.CheckCircle else Icons.Outlined.RemoveCircleOutline, null, tint = if (allowed) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(stringResource(YOU_CAN.getValue(feature)) + stringResource(if (allowed) R.string.grant_allowed_suffix else R.string.grant_not_allowed_suffix), modifier = Modifier.padding(start = 12.dp).weight(1f))
                    if (!allowed) TextButton(onClick = { onCommand("requestGrant", listOf("peerId" to peer.id, "feature" to feature)) }, enabled = online) { Text(stringResource(R.string.action_ask_device, peer.name)) }
                }
            }
        }
        if (peer.allows("battery") == true) {
            item { SectionTitle(stringResource(R.string.device_settings_automations)) }
            item(key = "automation-battery") {
                DevicePermissionToggle(stringResource(R.string.device_settings_battery_alert), peer.permissions.alertLowBattery, editable, motion) { on ->
                    onCommand("setPermission", listOf("peerId" to peer.id, "permission" to "batteryAlert", "value" to if (on) "allow" else "block"))
                }
            }
        }
        item { SectionTitle(stringResource(R.string.device_settings_connection)) }
        item {
            Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface) {
                Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(peer.status(state.running).text(), style = MaterialTheme.typography.titleMedium)
                    if (peer.address.isNotBlank()) Text(peer.address, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    OutlinedButton(onClick = { onCommand("testConnection", listOf("peerId" to peer.id)) }, enabled = online) { Text(stringResource(R.string.action_test_connection)) }
                }
            }
        }
        item { TextButton(onClick = { forget = true }, enabled = state.running, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.action_forget_device), color = MaterialTheme.colorScheme.error) } }
    }
    if (forget) AlertDialog(onDismissRequest = { forget = false }, text = { Text(stringResource(R.string.forget_question, peer.name)) },
        confirmButton = { TextButton(onClick = { forget = false; onCommand("unpair", listOf("peerId" to peer.id)); onForgotten() }) { Text(stringResource(R.string.action_forget), color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = { forget = false }) { Text(stringResource(R.string.action_cancel)) } })
}

@Composable private fun SectionTitle(text: String) {
    Text(text, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 12.dp).semantics { heading() })
}

/** "Allow notification access": Android's own permission, next to the switch that needs it. */
@Composable private fun AccessRow(title: String, help: String, onClick: () -> Unit) {
    Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.secondaryContainer) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(help, style = MaterialTheme.typography.bodyMedium)
            Button(onClick = onClick) { Text(title) }
        }
    }
}
