package app.oneconnect.android

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.runtime.mutableStateOf
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class InterfaceTest {
    @get:Rule val compose = createComposeRule()

    @Test fun pairingShowsCodeAndRequiresAnExplicitDecision() {
        val actions = mutableListOf<String>()
        compose.setContent {
            OneConnectTheme {
                ScreenFixture(AppState(snapshot = Snapshot(pairingRequests = listOf(PairingRequest("r", "p", "Laptop", "01234 56789"))), running = true)) { action, _ -> actions += action }
            }
        }
        compose.onNodeWithText("01234 56789").assertIsDisplayed()
        compose.onNodeWithText("Codes match").assertIsDisplayed()
        assertEquals(emptyList<String>(), actions)
        compose.onNodeWithText("Reject").performClick()
        assertEquals(listOf("rejectPairing"), actions)
    }

    @Test fun emptyDevicesNeverClaimsAConnection() {
        compose.setContent { OneConnectTheme { ScreenFixture(AppState(running = true)) { _, _ -> } } }
        compose.onNodeWithText("0 connected · Nearby discovery unavailable").assertExists()
    }

    @Test fun offlinePeerControlsSendExactIncomingGrantAndWaitForSnapshot() {
        val peer = Peer("offline-peer", "Laptop", paired = true, online = false)
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(peer)), running = true))
        val commands = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state.value) { action, fields -> commands += action to fields.toMap() } } }
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Laptop"))
        compose.onNodeWithText("Laptop").performClick()
        compose.onNodeWithText("Allow from this device").assertExists()
        compose.onNodeWithContentDescription("Files and photos").performScrollTo().assertIsOn().assertIsEnabled().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "offline-peer", "permission" to "files", "value" to "block"), commands.single())
        // A pending command does not change the switch without an engine snapshot.
        compose.onNodeWithContentDescription("Files and photos").assertIsOn()
        compose.runOnIdle { state.value = state.value.copy(snapshot = Snapshot(peers = listOf(peer.copy(permissions = PeerPermissions(receiveFiles = false))))) }
        compose.onNodeWithContentDescription("Files and photos").assertIsOff().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "offline-peer", "permission" to "files", "value" to "allow"), commands.last())
        compose.onNodeWithContentDescription("Text and links").performScrollTo().assertIsOn().performClick()
        assertEquals("setPermission" to mapOf("peerId" to "offline-peer", "permission" to "text", "value" to "block"), commands.last())
        compose.runOnIdle { state.value = state.value.copy(busy = true) }
        compose.onNodeWithContentDescription("Text and links").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Files and photos").assertIsNotEnabled()
    }

    @androidx.compose.runtime.Composable
    private fun ScreenFixture(state: AppState, onCancelQueue: () -> Unit = {}, onAction: (String, List<Pair<String, String>>) -> Unit) {
        OneConnectScreen(state, dark = true, motion = false, onCommand = onAction, onSendText = { _, _ -> }, onPickFile = { },
            onClipboard = { "" }, onCopy = { }, onReceivedFile = { }, onSaveReceivedFile = { }, onRename = { }, onRunningChange = { }, onNotifications = { }, onThemeChange = { },
            onMotionChange = { }, onShareTo = { }, onDiscardShare = { }, onClearMessage = { }, onCancelFileQueue = onCancelQueue)
    }

    @Test fun fileQueueReportsFailuresAndKeepsOtherControlsAvailable() {
        val peer = Peer("peer", "Laptop", paired = true, online = true)
        val other = Transfer("unrelated", "peer", "Other transfer.bin", direction = "send", status = "sending", totalBytes = 100)
        val queue = SendQueueState(listOf(
            QueuedFile("first", "peer", "Laptop", "Sent photo.jpg", status = "complete"),
            QueuedFile("second", "peer", "Laptop", "Unavailable.pdf", status = "failed", error = "This provider is unavailable."),
            QueuedFile("third", "peer", "Laptop", "Selected file 3"),
        ), active = true)
        val state = AppState(snapshot = Snapshot(peers = listOf(peer), transfers = listOf(other)), running = true, sendQueue = queue)
        var cancelledQueue = 0
        val actions = mutableListOf<Pair<String, Map<String, String>>>()
        compose.setContent { OneConnectTheme { ScreenFixture(state, onCancelQueue = { cancelledQueue++ }) { action, fields -> actions += action to fields.toMap() } } }
        compose.onNodeWithText("1 sent · 1 failed · 1 queued").assertExists()
        compose.onNodeWithText("Stop sending").performScrollTo().performClick()
        assertEquals(1, cancelledQueue)
        assertEquals(emptyList<Pair<String, Map<String, String>>>(), actions)
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Other transfer.bin"))
        compose.onNodeWithContentDescription("Cancel transfer").performClick()
        assertEquals("cancelTransfer" to mapOf("transferId" to "unrelated"), actions.single())
        compose.onNodeWithContentDescription("Devices").performClick()
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Laptop"))
        compose.onNodeWithText("Laptop").performClick()
        compose.onNodeWithText("Send files").performScrollTo().assertIsNotEnabled()
        compose.onNodeWithContentDescription("Files and photos").performScrollTo().assertIsEnabled()
    }
}
