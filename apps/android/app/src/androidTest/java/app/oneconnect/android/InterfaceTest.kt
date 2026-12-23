package app.oneconnect.android

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.runtime.mutableStateOf
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class InterfaceTest {
    @get:Rule val compose = createComposeRule()

    @Test fun guestSharingCanBeStoppedFromOutsideSettings() {
        val actions = mutableListOf<String>()
        val snapshot = Snapshot(guestUntil = System.currentTimeMillis() / 1000 + 600)
        val state = mutableStateOf(AppState(snapshot = snapshot, running = true))
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { action, _ -> actions += action } } }
        compose.onNodeWithText("Anyone nearby can send you files", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Stop").performClick()
        assertEquals(listOf("closeGuestWindow"), actions)
        compose.runOnIdle { state.value = state.value.copy(snapshot = snapshot.copy(guestUntil = null)) }
        compose.onNodeWithText("Anyone nearby can send you files", substring = true).assertDoesNotExist()
    }

    @Test fun aLongFolderOfferKeepsBothChoicesReachableAndShowsTheCount() {
        val offer = FileOffer("offer", "laptop", "a".repeat(200), 1024, files = 12)
        val state = AppState(snapshot = Snapshot(fileOffers = listOf(offer)), running = true)
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithText("Accept").assertIsDisplayed()
        compose.onNodeWithText("Folder with 12 files").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Decline").assertIsDisplayed().performClick()
        assertEquals("answerFileOffer" to mapOf("offerId" to "offer", "accept" to "false"), actions.single())
    }

    @Test fun scannerKeepsCameraOptionalAndReturnsToManualPairing() {
        val context = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
        // The fixture starts with cleared app data and never grants CAMERA.
        assertEquals(android.content.pm.PackageManager.PERMISSION_DENIED,
            androidx.core.content.ContextCompat.checkSelfPermission(context, android.Manifest.permission.CAMERA))
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(AppState(running = true)) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithText("Add device").performClick()
        compose.onNodeWithText("Scan code").performClick()
        compose.onNodeWithText("Camera images stay on this phone.").assertIsDisplayed()
        compose.onNodeWithText("Allow camera").assertIsDisplayed()
        assertEquals(android.content.pm.PackageManager.PERMISSION_DENIED,
            androidx.core.content.ContextCompat.checkSelfPermission(context, android.Manifest.permission.CAMERA))
        compose.onNodeWithText("Use an address").performClick()
        compose.onNodeWithText("Other ways").performClick()
        compose.onNodeWithText("IP address and port").performTextInput("192.168.1.5:45454")
        compose.onNodeWithText("Connect", useUnmergedTree = true).performClick()
        assertEquals("connect" to mapOf("address" to "192.168.1.5:45454"), actions.single())
    }

    @Test fun pairingShowsCodeAndRequiresAnExplicitDecision() {
        val selected = PairingRequest("selected-request", "selected-peer", "My laptop", "01234 56789")
        val incoming = PairingRequest("incoming-request", "incoming-peer", "Other phone", "98765 43210")
        val state = mutableStateOf(AppState(snapshot = Snapshot(pairingRequests = listOf(incoming, selected)), running = true))
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent {
            OneConnectTheme {
                ScreenFixture(state.value, onSelectPairing = { state.value = state.value.selectIncomingPairing(it) }) {
                    action, fields -> actions += action to fields.toMap()
                }
            }
        }
        compose.onNodeWithText(selected.verificationCode).assertDoesNotExist()
        compose.onNodeWithText(incoming.verificationCode).assertDoesNotExist()
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasTestTag("pairing-request-${incoming.id}"))
        compose.onNodeWithTag("pairing-request-${incoming.id}").performClick()
        compose.onNodeWithText(incoming.verificationCode).assertIsDisplayed()
        compose.onNodeWithText("Cancel").performClick()
        assertEquals("rejectPairing" to mapOf("requestId" to incoming.id), actions.single())
        compose.runOnIdle { state.value = state.value.copy(incomingPairing = null,
            outgoingConnection = OutgoingConnection(1, "192.168.1.2:45454", ConnectReceipt(selected.peerId, "session", selected.id, false)))
            .withPairingSnapshot(state.value.snapshot) }
        compose.onNodeWithText("01234 56789").assertIsDisplayed()
        compose.onNodeWithText(incoming.verificationCode).assertDoesNotExist()
        compose.onNodeWithText("Codes match").assertIsDisplayed()
        compose.runOnIdle { state.value = state.value.withPairingSnapshot(Snapshot(pairingRequests = listOf(incoming))) }
        compose.onNodeWithText("Couldn’t connect").assertIsDisplayed()
        compose.onNodeWithText(incoming.verificationCode).assertDoesNotExist()
        compose.onNodeWithText("Try again").performClick()
        assertEquals("connect" to mapOf("address" to "192.168.1.2:45454"), actions.last())
    }

    @Test fun aScannedCodeAsksOnceByNameWithoutAComparison() {
        val peer = Peer("pc", "Work PC", platform = "windows", deviceType = "desktop")
        val request = PairingRequest("scan-request", peer.id, peer.name, "01234 56789", fromCode = true)
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(peer), pairingRequests = listOf(request)), running = true)
            .selectIncomingPairing(request.id))
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithText("Add Work PC (Windows PC)?").assertIsDisplayed()
        compose.onNodeWithText(request.verificationCode).assertDoesNotExist()
        compose.onNodeWithText("Codes match").assertDoesNotExist()
        compose.onNodeWithText("Add").performClick()
        assertEquals("approvePairing" to mapOf("requestId" to request.id), actions.single())
        // The scanning side has already consented and only waits.
        compose.runOnIdle { state.value = state.value.copy(snapshot = state.value.snapshot.copy(pairingRequests = listOf(request.copy(approvedLocally = true)))) }
        compose.onNodeWithText("Waiting for Work PC…").assertIsDisplayed()
        compose.onNodeWithText("Add").assertDoesNotExist()
    }

    @Test fun opensALinkOnAPcThatAllowsIt() {
        val pc = Peer("pc", "Work PC", platform = "windows", deviceType = "desktop", paired = true, online = true,
            capabilities = mapOf("open" to 1), grantsFromPeer = listOf("files", "text", "open"))
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(AppState(snapshot = Snapshot(peers = listOf(pc)), running = true)) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithText("Work PC").performClick()
        compose.onNode(hasSetTextAction()).performTextInput("plain words")
        compose.onNodeWithContentDescription("Open on Work PC").assertDoesNotExist()
        compose.onNode(hasSetTextAction()).performTextClearance()
        compose.onNode(hasSetTextAction()).performTextInput("https://example.com/recipe")
        compose.onNodeWithContentDescription("Open on Work PC").performClick()
        assertEquals("openOnDevice" to mapOf("peerId" to "pc", "url" to "https://example.com/recipe"), actions.single())
    }

    @Test fun offersAPcsTouchpadPresenterAndQuickActionsOnlyWhenAllowed() {
        val commands = kotlinx.serialization.json.Json.parseToJsonElement("""{"items":[{"id":"sleep","confirm":true},{"id":"custom:0","name":"Backup","confirm":true}]}""")
        val pc = Peer("pc", "Work PC", platform = "windows", deviceType = "desktop", paired = true, online = true,
            capabilities = mapOf("input" to 1, "input.share" to 1, "commands" to 1, "commands.share" to 1), grantsFromPeer = listOf("files", "text", "input", "commands"))
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(pc), channels = listOf(ChannelState("pc/commands/list", "pc", "commands", "list", commands))), running = true))
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { _, _ -> } } }
        compose.onNodeWithText("Work PC").performClick()
        // Sleep asks first.
        compose.onNode(hasText("Sleep") and hasClickAction()).performScrollTo().performClick()
        compose.onNodeWithText("Sleep on Work PC?").assertIsDisplayed()
        compose.onNodeWithText("Cancel").performClick()
        compose.onNode(hasText("Backup") and hasClickAction()).assertExists()
        compose.onNode(hasText("Touchpad") and hasClickAction()).performScrollTo().performClick()
        compose.onNodeWithContentDescription("Touchpad for Work PC").assertIsDisplayed()
        compose.onNodeWithText("Right click").assertIsDisplayed()
        // A PC that stops allowing input and quick actions no longer offers them.
        compose.runOnIdle { state.value = state.value.copy(snapshot = state.value.snapshot.copy(peers = listOf(pc.copy(grantsFromPeer = listOf("files", "text"))))) }
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Presenter").assertDoesNotExist()
        compose.onNodeWithText("Backup").assertDoesNotExist()
    }

    @Test fun ringsLocksAndStopsARing() {
        val pc = Peer("pc", "Work PC", platform = "windows", deviceType = "desktop", paired = true, online = true,
            capabilities = mapOf("ring" to 1, "lock" to 1, "awake" to 1), grantsFromPeer = listOf("files", "text", "ring", "lock"))
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(pc)), running = true))
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithText("Work PC").performClick()
        compose.onNode(hasText("Ring") and hasClickAction()).performScrollTo().performClick()
        assertEquals("requestAction" to mapOf("peerId" to "pc", "kind" to "ring", "active" to "true"), actions.last())
        compose.onNode(hasText("Lock") and hasClickAction()).performClick()
        assertEquals("requestAction" to mapOf("peerId" to "pc", "kind" to "lock", "active" to "true"), actions.last())
        // Keep awake isn't allowed by the PC, so it isn't offered.
        compose.onNodeWithText("Keep awake").assertDoesNotExist()
        compose.runOnIdle { state.value = state.value.copy(snapshot = state.value.snapshot.copy(actions = listOf(
            DeviceAction("out:pc:ring", "pc", "ring", incoming = false),
            DeviceAction("out:pc:lock", "pc", "lock", incoming = false, error = "Not allowed")))) }
        compose.onNode(hasText("Stop ringing") and hasClickAction()).performClick()
        assertEquals("requestAction" to mapOf("peerId" to "pc", "kind" to "ring", "active" to "false"), actions.last())
        compose.onNodeWithText("Work PC didn’t do that: Not allowed").assertExists()
        // The PC rings this phone: Stop is offered at once.
        compose.runOnIdle { state.value = state.value.copy(snapshot = state.value.snapshot.copy(actions = listOf(DeviceAction("in:pc:ring", "pc", "ring", incoming = true)))) }
        compose.onNodeWithText("Work PC is ringing this phone").assertIsDisplayed()
        compose.onNodeWithText("Stop").performClick()
        assertEquals("stopAction" to mapOf("peerId" to "pc", "kind" to "ring"), actions.last())
    }

    @Test fun emptyDevicesNeverClaimsAConnection() {
        compose.setContent { OneConnectTheme { ScreenFixture(AppState(running = true)) { _, _ -> } } }
        compose.onNodeWithText("No devices connected").assertExists()
        compose.onNodeWithText("No devices yet").assertExists()
    }

    @Test fun offlinePeerControlsSendExactIncomingGrantAndWaitForSnapshot() {
        val peer = Peer("offline-peer", "Laptop", paired = true, online = false)
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(peer)), running = true))
        val commands = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { action, fields -> commands += action to fields.toMap() } } }
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Laptop"))
        compose.onNodeWithText("Laptop").performClick()
        compose.onNodeWithContentDescription("Laptop settings").performClick()
        compose.onNodeWithText("Laptop can").assertExists()
        // Files are three choices since Ask before receiving; Accept automatically is the default.
        compose.onNodeWithText("Accept automatically").performScrollTo().assertIsSelected()
        compose.onNodeWithText("Don’t allow").assertIsEnabled().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "offline-peer", "permission" to "files", "value" to "block"), commands.single())
        // A pending command does not change the choice without an engine snapshot.
        compose.onNodeWithText("Accept automatically").assertIsSelected()
        compose.runOnIdle { state.value = state.value.copy(snapshot = Snapshot(peers = listOf(peer.copy(permissions = PeerPermissions(receiveFiles = false))))) }
        compose.onNodeWithText("Don’t allow").assertIsSelected()
        compose.onNodeWithText("Accept automatically").performClick()
        assertEquals("setPermission" to mapOf("peerId" to "offline-peer", "permission" to "files", "value" to "allow"), commands.last())
        compose.onNodeWithContentDescription("Send you text and links").performScrollTo().assertIsOn().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "offline-peer", "permission" to "text", "value" to "block"), commands.last())
        // No global lock: other controls stay usable while one change is in flight.
        compose.runOnIdle { state.value = state.value.copy(busy = true) }
        compose.onNodeWithText("Ask each time").assertIsEnabled()
        compose.runOnIdle { state.value = state.value.copy(running = false) }
        compose.onNodeWithText("Ask each time").assertIsNotEnabled()
    }

    @androidx.compose.runtime.Composable
    private fun ScreenFixture(state: AppState, onCancelQueue: () -> Unit = {}, onSelectPairing: (String) -> Unit = {},
        pendingShare: PendingShare? = null, onShareTo: (String) -> Unit = {},
        onGroup: GroupAction = { _, _ -> },
        onAction: (String, List<Pair<String, String>>) -> Unit) {
        OneConnectScreen(state, theme = ThemeChoice.DARK, motion = false, pendingShare = pendingShare, onCommand = onAction, onSendText = { _, _ -> }, onGroup = onGroup, onPickFile = { },
            onClipboard = { "" }, onCopy = { }, onReceivedFile = { }, onSaveReceivedFile = { }, onRename = { }, onRunningChange = { }, onNotifications = { }, onThemeChange = { },
            onMotionChange = { }, onShareTo = onShareTo, onDiscardShare = { }, onClearMessage = { }, onCancelFileQueue = onCancelQueue,
            onSelectPairingRequest = onSelectPairing)
    }

    @Test fun aGroupChoosesItsDevicesAndSendsToAllOfThem() {
        val phone = Peer("pc", "Work PC", platform = "windows", deviceType = "desktop", paired = true, online = true)
        val laptop = Peer("laptop", "Laptop", platform = "linux", deviceType = "laptop", paired = true)
        val home = DeviceGroup("g1", "Home", listOf("pc"))
        val groups = mutableListOf<Pair<String, Map<String, kotlinx.serialization.json.JsonElement>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(AppState(snapshot = Snapshot(peers = listOf(phone, laptop), groups = listOf(home)), running = true),
            onGroup = { action, fields -> groups += action to fields }) { _, _ -> } } }
        compose.onNodeWithTag("group-g1").performScrollTo().performClick()
        compose.onNodeWithText("Devices in Home").assertIsDisplayed()
        compose.onNode(hasText("Laptop") and hasAnyAncestor(hasScrollAction())).performClick()
        assertEquals("setGroupMembers", groups.last().first)
        assertEquals(listOf("pc", "laptop"), (groups.last().second["members"] as kotlinx.serialization.json.JsonArray).map { (it as kotlinx.serialization.json.JsonPrimitive).content })
        compose.onNode(hasSetTextAction()).performTextInput("Dinner at 7")
        compose.onNodeWithContentDescription("Send").performClick()
        assertEquals("sendTextToGroup", groups.last().first)
        assertEquals("Dinner at 7", (groups.last().second["text"] as kotlinx.serialization.json.JsonPrimitive).content)
    }

    @Test fun shareSheetQueuesForAnOfflinePeerAndRespectsServiceAndQueueState() {
        val peer = Peer("offline-peer", "Laptop", paired = true)
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(peer)), running = true))
        val share = PendingShare(files = listOf(android.net.Uri.parse("content://test/document/one")))
        val recipients = mutableListOf<String>()
        compose.setContent { OneConnectTheme {
            ScreenFixture(state.value, pendingShare = share, onShareTo = { recipients += it }) { _, _ -> }
        } }
        val target = hasText("Laptop") and hasClickAction() and hasAnyAncestor(isDialog())
        compose.onNodeWithText("Offline · Send when it connects").assertIsDisplayed()
        compose.onNode(target).assertIsEnabled().performClick()
        assertEquals(listOf(peer.id), recipients)
        compose.runOnIdle { state.value = state.value.copy(sendQueue = SendQueueState(active = true)) }
        compose.onNode(target).assertIsNotEnabled()
        compose.runOnIdle { state.value = state.value.copy(running = false, sendQueue = SendQueueState()) }
        compose.onNode(target).assertIsNotEnabled()
    }

    @Test fun fileQueueReportsFailuresAndKeepsOtherControlsAvailable() {
        val peer = Peer("peer", "Laptop", paired = true, online = true)
        val other = Transfer("unrelated", "peer", "Other transfer.bin", direction = "send", status = "sending", totalBytes = 100)
        val queue = SendQueueState(listOf(
            QueuedFile("first", "peer", "Laptop", "Sent photo.jpg", status = "complete"),
            QueuedFile("second", "peer", "Laptop", "Unavailable.pdf", status = "failed", error = UiText.Raw("This provider is unavailable.")),
            QueuedFile("third", "peer", "Laptop", "Selected file 3"),
        ), active = true)
        val state = AppState(snapshot = Snapshot(peers = listOf(peer), transfers = listOf(other)), running = true, sendQueue = queue)
        var cancelledQueue = 0
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state, onCancelQueue = { cancelledQueue++ }) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithContentDescription("Open Laptop").performClick()
        compose.onNodeWithText("1 delivered · 1 failed · 1 remaining").assertExists()
        compose.onNodeWithText("Stop sending").performScrollTo().performClick()
        assertEquals(1, cancelledQueue)
        assertEquals(emptyList<Pair<String, Map<String, String>>>(), actions)
        // Sending more files waits for this queue; everything else stays usable.
        compose.onNodeWithText("Send files").assertIsNotEnabled()
        compose.onNodeWithText("Send clipboard").assertIsEnabled()
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Other transfer.bin"))
        compose.onNodeWithText("Cancel Other transfer.bin").performClick()
        assertEquals("cancelTransfer" to mapOf("transferId" to "unrelated"), actions.single())
    }

    @Test fun batterySharingStartsPrivateAndWaitsForTheSavedOfflineGrant() {
        val peer = Peer("battery-peer", "Laptop", paired = true, online = false)
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(peer)), running = true))
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Laptop"))
        compose.onNodeWithText("Laptop").performClick()
        compose.onNodeWithContentDescription("Laptop settings").performClick()
        compose.onNodeWithText("Laptop can").assertExists()
        compose.onNodeWithContentDescription("See your battery").performScrollTo().assertIsOff().assertIsEnabled().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "battery-peer", "permission" to "battery", "value" to "allow"), actions.single())
        compose.onNodeWithContentDescription("See your battery").assertIsOff()
        compose.runOnIdle { state.value = state.value.copy(snapshot = Snapshot(peers = listOf(peer.copy(permissions = PeerPermissions(shareBattery = true))))) }
        compose.onNodeWithContentDescription("See your battery").assertIsOn().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "battery-peer", "permission" to "battery", "value" to "block"), actions.last())
        compose.runOnIdle { state.value = state.value.copy(running = false) }
        compose.onNodeWithContentDescription("See your battery").assertIsNotEnabled()
    }

    @Test fun batteryReadingDisappearsWhenItsDeviceDisconnects() {
        val peer = Peer("battery-peer", "Laptop", paired = true, online = true,
            battery = RemoteBattery(72, true, System.currentTimeMillis() / 1000))
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(peer)), running = true))
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { _, _ -> } } }
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Laptop"))
        compose.onNodeWithContentDescription("Charging 72 percent").assertExists()
        compose.runOnIdle { state.value = state.value.copy(snapshot = Snapshot(peers = listOf(peer.copy(online = false)))) }
        compose.onNodeWithContentDescription("Charging 72 percent").assertDoesNotExist()
    }
}
