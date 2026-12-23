package app.oneconnect.android

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.ensureActive
import java.io.File
import kotlin.coroutines.coroutineContext

/** `target` is set when the person chose a device's Direct Share target. */
data class PendingShare(val text: String? = null, val files: List<Uri> = emptyList(), val target: String? = null)

class MainActivity : ComponentActivity() {
    private var pendingShare by mutableStateOf<PendingShare?>(null)
    /** A device to open, from a notification, the tray of shortcuts or Direct Share. */
    private var openDevice by mutableStateOf<String?>(null)
    private var openAddDevice by mutableStateOf(false)
    private var fileRecipient: String? = null
    private var fileToSave: File? = null
    private var exporting by mutableStateOf(false)
    private val saveFilePicker = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val uri = result.data?.data
        val source = fileToSave
        fileToSave = null
        if (result.resultCode == RESULT_OK && uri != null && source != null) lifecycleScope.launch {
            exporting = true
            try {
                withContext(Dispatchers.IO) {
                    source.inputStream().use { input ->
                        contentResolver.openOutputStream(uri, "w")?.use { output ->
                            val buffer = ByteArray(64 * 1024)
                            while (true) {
                                coroutineContext.ensureActive()
                                val count = input.read(buffer)
                                if (count < 0) break
                                output.write(buffer, 0, count)
                            }
                        } ?: throw UiTextException(uiText(R.string.phone_folder_unreadable))
                    }
                }
                android.widget.Toast.makeText(this@MainActivity, getString(R.string.phone_file_saved), android.widget.Toast.LENGTH_SHORT).show()
            } catch (error: Exception) {
                android.widget.Toast.makeText(this@MainActivity, error.toUiText(R.string.phone_save_failed).resolve(resources), android.widget.Toast.LENGTH_LONG).show()
            } finally { exporting = false }
        }
    }
    private val notificationPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { }
    private var localNetworkAllowed by mutableStateOf(true)
    private val localNetworkPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        localNetworkAllowed = granted
        if (granted) startConnections()
    }
    private val filePicker = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { files ->
        val peer = fileRecipient
        if (files.isNotEmpty() && peer != null) ConnectionRepository.enqueueFiles(this, peer, files)
        fileRecipient = null
    }

    private val libraryPicker = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { files ->
        if (files.isNotEmpty()) lifecycleScope.launch { ConnectionRepository.publishFiles(this@MainActivity, files) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        ShizukuLink.attach(this)
        fileRecipient = savedInstanceState?.getString("file_recipient")
        fileToSave = savedInstanceState?.getString("file_to_save")?.let { value ->
            File(value).canonicalFile.takeIf { it.parentFile == File(filesDir, "received").canonicalFile && it.isFile }
        }
        readShare(intent)
        readNavigation(intent)
        // Android lets only the focused app read the clipboard, so copies are
        // noticed by the change listener while focused, and checked on focus.
        getSystemService(ClipboardManager::class.java).addPrimaryClipChangedListener(clipListener)
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                ConnectionRepository.state.collect { state -> ClipboardSync.receive(this@MainActivity, state.snapshot) }
            }
        }
        setContent {
            val state by ConnectionRepository.state.collectAsStateWithLifecycle()
            val prefs = remember { getSharedPreferences("oneconnect", Context.MODE_PRIVATE) }
            // Dark by default. The old switch saved a value on every start, so
            // only an explicit choice in the new setting is kept.
            var theme by remember { mutableStateOf(ThemeChoice.from(prefs.getString("theme", null))) }
            val dark = theme.isDark(androidx.compose.foundation.isSystemInDarkTheme())
            var notificationOptions by remember { mutableStateOf(NotificationOptions.load(this@MainActivity)) }
            var motion by remember { mutableStateOf(prefs.getBoolean("motion", true)) }
            val setup = rememberSetupController()
            var welcomed by remember { mutableStateOf(PhoneSetup.welcomed(this@MainActivity)) }
            var keepPrivate by remember { mutableStateOf(ReceivedFiles.keepPrivate(this@MainActivity)) }
            // Direct Share is an explicit recipient choice; paired offline devices queue too.
            LaunchedEffect(pendingShare, state.snapshot.peers, state.running, state.sendQueue.active) {
                val share = pendingShare ?: return@LaunchedEffect
                if (!state.running) return@LaunchedEffect
                val target = state.snapshot.peers.find { it.id == share.target && it.paired } ?: return@LaunchedEffect
                if (share.files.isNotEmpty() && state.sendQueue.active) return@LaunchedEffect
                deliverShare(target.id)
            }
            SideEffect {
                WindowCompat.getInsetsController(window, window.decorView).apply {
                    isAppearanceLightStatusBars = !dark
                    isAppearanceLightNavigationBars = !dark
                }
            }
            // Ask for alerts in context: right after the first device is added.
            val paired = state.snapshot.peers.any { it.paired }
            LaunchedEffect(paired) {
                if (paired && !prefs.getBoolean("asked_notifications", false)) {
                    prefs.edit().putBoolean("asked_notifications", true).apply()
                    if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(this@MainActivity, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
                        notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            }
            OneConnectTheme(dark) {
                OneConnectScreen(
                    state = state.copy(busy = state.busy || exporting), theme = theme, motion = motion, pendingShare = pendingShare,
                    onCommand = { action, fields -> lifecycleScope.launch { ConnectionRepository.command(action, *fields.toTypedArray()) } },
                    onGroup = { action, fields -> lifecycleScope.launch { ConnectionRepository.group(action, fields) } },
                    onSendText = { peer, text -> lifecycleScope.launch { ConnectionRepository.sendText(peer, text) } },
                    notificationOptions = notificationOptions,
                    onNotificationOptions = { notificationOptions = it; it.save(this@MainActivity) },
                    onSendClipboard = { peer, text -> lifecycleScope.launch { ConnectionRepository.sendText(peer, text, "clipboard") } },
                    onPublishFiles = { photos -> libraryPicker.launch(arrayOf(if (photos) "image/*" else "*/*")) },
                    onPickPhotos = { peer -> fileRecipient = peer; filePicker.launch(arrayOf("image/*")) },
                    onPickFile = { peer -> fileRecipient = peer; filePicker.launch(arrayOf("*/*")) },
                    onClipboard = {
                        val clipboard = getSystemService(ClipboardManager::class.java)
                        clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
                    },
                    onCopy = { text -> getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("OneConnect", text)) },
                    onReceivedFile = { transfer -> startSafely { ReceivedFiles.shareIntent(this, state.snapshot, transfer, getString(R.string.action_share)) } },
                    onOpenReceived = { transfer -> startSafely { ReceivedFiles.openIntent(this, state.snapshot, transfer) } },
                    onOpenLink = { message -> if (isLink(message.text)) startSafely { Intent(Intent.ACTION_VIEW, Uri.parse(message.text.trim())).addCategory(Intent.CATEGORY_BROWSABLE) } },
                    savedToDownloads = { transfer -> ReceivedFiles.savedUri(this, transfer.id) != null },
                    keepPrivate = keepPrivate,
                    localNetwork = if (LocalNetworkAccess.required(this)) localNetworkAllowed else null,
                    onFixLocalNetwork = { startSafely { LocalNetworkAccess.settingsIntent(this).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) } },
                    onKeepPrivate = { keepPrivate = it; ReceivedFiles.setKeepPrivate(this, it) },
                    initialDevice = openDevice,
                    openAddDevice = openAddDevice,
                    // Handled once, so the same notification or shortcut works again next time.
                    onNavigated = { openDevice = null; openAddDevice = false },
                    setup = setup,
                    // Someone who already uses OneConnect gets the card on the device list, not the introduction.
                    showWelcome = !welcomed && !paired && pendingShare == null,
                    onWelcomed = { PhoneSetup.setWelcomed(this); welcomed = true; if (!localNetworkAllowed) localNetworkPermission.launch(LocalNetworkAccess.PERMISSION) },
                    onSaveReceivedFile = { transfer ->
                        runCatching {
                            fileToSave = receivedFile(state.snapshot, transfer)
                            val type = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(fileToSave!!.extension.lowercase()) ?: "application/octet-stream"
                            saveFilePicker.launch(Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type).putExtra(Intent.EXTRA_TITLE, transfer.fileName))
                        }.onFailure { android.widget.Toast.makeText(this, it.toUiText(R.string.phone_open_failed).resolve(resources), android.widget.Toast.LENGTH_LONG).show() }
                    },
                    onRename = { name -> lifecycleScope.launch { ConnectionRepository.rename(this@MainActivity, name) } },
                    onRunningChange = { if (it) startConnections() else {
                        ConnectionRepository.dismissConnectionFlow()
                        startService(Intent(this, ConnectionService::class.java).setAction(ConnectionService.STOP))
                    } },
                    onNotifications = { askNotifications() },
                    onThemeChange = { theme = it; prefs.edit().putString("theme", it.name.lowercase()).remove("dark_theme").apply() },
                    onMotionChange = { motion = it; prefs.edit().putBoolean("motion", it).apply() },
                    onShareTo = { peer -> deliverShare(peer) },
                    onDiscardShare = { pendingShare = null; setIntent(Intent(this@MainActivity, MainActivity::class.java).setAction(Intent.ACTION_MAIN)) },
                    onClearMessage = { ConnectionRepository.clearMessage() },
                    onCancelFileQueue = { ConnectionRepository.cancelFileQueue() },
                    onSelectPairingRequest = { ConnectionRepository.selectPairingRequest(it) },
                    onDismissConnectionFlow = { ConnectionRepository.dismissConnectionFlow() },
                    onScanCode = { payload -> lifecycleScope.launch { ConnectionRepository.connectInvitation(payload) } },
                )
            }
        }
        // Android 17: ask for local network access before the first connection.
        localNetworkAllowed = LocalNetworkAccess.granted(this)
        // A first start asks from the setup screen instead, with the reason next to it.
        if (!localNetworkAllowed) { if (PhoneSetup.welcomed(this)) localNetworkPermission.launch(LocalNetworkAccess.PERMISSION) }
        // Off stays off until the person turns it on, here or with the tile.
        else if (!ConnectionRepository.state.value.running && !StartOnBoot.paused(this)) startConnections()
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) PowerOff.leaveWhenUnused(applicationContext)
    }

    private val clipListener = ClipboardManager.OnPrimaryClipChangedListener { if (hasWindowFocus()) shareClipboard() }
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // Back from system settings: pick up a changed answer.
        if (hasFocus) ShizukuLink.refresh()
        if (hasFocus && !localNetworkAllowed && LocalNetworkAccess.granted(this)) { localNetworkAllowed = true; startConnections() }
        if (hasFocus) shareClipboard()
    }
    override fun onDestroy() {
        getSystemService(ClipboardManager::class.java).removePrimaryClipChangedListener(clipListener)
        super.onDestroy()
    }
    private fun shareClipboard() {
        val snapshot = ConnectionRepository.state.value.snapshot
        if (snapshot.peers.none { it.paired && it.online && it.permissions.syncClipboard }) { ClipboardSync.changed("", emptyList()); return }
        val item = runCatching { getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0) }.getOrNull()
        val image = item?.uri?.takeIf { item.text.isNullOrEmpty() && contentResolver.getType(it)?.startsWith("image/") == true }
        // A copied image goes as a file to devices with shared clipboard, announced so they paste it.
        if (image != null) {
            ClipboardSync.changed(image.toString(), snapshot.peers).forEach { peer ->
                lifecycleScope.launch {
                    val name = runCatching { contentResolver.query(image, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } }.getOrNull()
                    if (name != null && ConnectionRepository.channelSend(peer, "clipboard", "image", kotlinx.serialization.json.buildJsonObject { put("name", kotlinx.serialization.json.JsonPrimitive(name)) }))
                        ConnectionRepository.sendFile(this@MainActivity, peer, image)
                }
            }
            return
        }
        val text = item?.text?.toString().orEmpty()
        // Respect Android's sensitive-content flag, set by password managers.
        val sensitive = runCatching { getSystemService(ClipboardManager::class.java).primaryClipDescription?.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true }.getOrDefault(false)
        if (sensitive) return
        ClipboardSync.changed(text, snapshot.peers).forEach { peer -> lifecycleScope.launch { ConnectionRepository.sendText(peer, text, "clipboardSync") } }
    }

    override fun onNewIntent(intent: Intent) { super.onNewIntent(intent); setIntent(intent); readShare(intent); readNavigation(intent) }

    private fun deliverShare(peer: String) {
        val share = pendingShare ?: return
        pendingShare = null
        setIntent(Intent(this, MainActivity::class.java).setAction(Intent.ACTION_MAIN))
        if (share.files.isNotEmpty()) ConnectionRepository.enqueueFiles(this, peer, share.files)
        share.text?.let { text -> lifecycleScope.launch { ConnectionRepository.sendText(peer, text, if (isLink(text)) "link" else "text") } }
        openDevice = peer
    }

    /** Notifications, shortcuts and Direct Share open the exact device. */
    private fun readNavigation(intent: Intent?) {
        intent?.getStringExtra(EXTRA_DEVICE)?.let { openDevice = it }
        if (intent?.action == ADD_DEVICE) openAddDevice = true
        // The tile turns OneConnect on through here where Android won't let it do so itself.
        if (intent?.action == RESUME && !ConnectionRepository.state.value.running && LocalNetworkAccess.granted(this)) startConnections()
    }

    private fun startSafely(build: () -> Intent) {
        runCatching { startActivity(build()) }.onFailure {
            android.widget.Toast.makeText(this, (it as? android.content.ActivityNotFoundException)?.let { getString(R.string.error_generic) } ?: it.toUiText(R.string.error_generic).resolve(resources), android.widget.Toast.LENGTH_LONG).show()
        }
    }

    companion object {
        const val EXTRA_DEVICE = "app.oneconnect.android.DEVICE"
        const val ADD_DEVICE = "app.oneconnect.android.ADD_DEVICE"
        const val RESUME = "app.oneconnect.android.RESUME"
    }
    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString("file_recipient", fileRecipient)
        outState.putString("file_to_save", fileToSave?.absolutePath)
        super.onSaveInstanceState(outState)
    }

    @Suppress("DEPRECATION")
    private fun readShare(intent: Intent?) {
        if (intent?.action !in setOf(Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE)) return
        val files = if (intent?.action == Intent.ACTION_SEND_MULTIPLE) {
            if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
            else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
        } else {
            listOfNotNull(if (Build.VERSION.SDK_INT >= 33) intent?.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent?.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
        }
        // Never interpret incoming share text as an instruction or execute it.
        val target = DeviceShortcuts.peerId(intent?.getStringExtra(androidx.core.content.pm.ShortcutManagerCompat.EXTRA_SHORTCUT_ID))
        pendingShare = PendingShare(intent?.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString(), files.filter { it.scheme == "content" }, target)
    }

    private fun startConnections() { ContextCompat.startForegroundService(this, Intent(this, ConnectionService::class.java)) }
    private fun askNotifications() {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        else startActivity(Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, packageName))
    }

    private fun receivedFile(snapshot: Snapshot, transfer: Transfer): File {
        val directory = File(snapshot.receiveDirectory).canonicalFile
        return File(directory, transfer.fileName).canonicalFile.also { ensure(it.parentFile == directory && it.isFile, R.string.phone_file_gone) }
    }
}
