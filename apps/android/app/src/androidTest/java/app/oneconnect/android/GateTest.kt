package app.oneconnect.android

import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The Phase 2 gate on the real screens: taps per task (plan §3.2; a system
 * picker or a paste is not a tap) and the Accessibility Test Framework checks
 * (labels, touch targets, contrast) on each main screen. Observed counts and
 * TalkBack passes with people are still part of the usability round.
 */
class GateTest {
    @get:Rule val compose = createAndroidComposeRule<androidx.activity.ComponentActivity>()

    private val pc = Peer("pc", "Work PC", platform = "windows", deviceType = "desktop", paired = true, online = true)
    private val laptop = Peer("laptop", "Laptop", platform = "windows", deviceType = "laptop", paired = true, online = true)
    private val received = Transfer("got", "pc", "scan.pdf", totalBytes = 10, transferredBytes = 10, direction = "receive", status = "complete", startedAt = 1)

    private class Record {
        val commands = mutableListOf<Pair<String, Map<String, String>>>()
        val texts = mutableListOf<Pair<String, String>>()
        val clipboard = mutableListOf<Pair<String, String>>()
        val picked = mutableListOf<String>()
        val opened = mutableListOf<String>()
    }

    private var taps = 0
    private fun SemanticsNodeInteraction.tap() { taps++; performClick() }

    @Composable private fun Screen(state: AppState, record: Record) {
        OneConnectScreen(state, theme = ThemeChoice.LIGHT, motion = false,
            onCommand = { action, fields -> record.commands += action to fields.toMap() },
            onSendText = { peer, text -> record.texts += peer to text }, onPickFile = { record.picked += it },
            onClipboard = { "From the clipboard" }, onCopy = { }, onReceivedFile = { }, onSaveReceivedFile = { }, onRename = { },
            onRunningChange = { }, onNotifications = { }, onThemeChange = { }, onMotionChange = { }, onShareTo = { }, onDiscardShare = { },
            onClearMessage = { }, onSendClipboard = { peer, text -> record.clipboard += peer to text },
            onOpenReceived = { record.opened += it.id }, savedToDownloads = { true })
    }

    private fun show(state: AppState, record: Record = Record()): Record {
        compose.setContent { OneConnectTheme { Screen(state, record) } }
        return record
    }

    @Test fun sendClipboardTakesOneTapFromTheDeviceList() {
        val record = show(AppState(snapshot = Snapshot(peers = listOf(pc, laptop)), running = true))
        compose.onAllNodesWithText("Send clipboard")[0].tap()
        assertEquals(listOf("pc" to "From the clipboard"), record.clipboard)
        assertTrue("$taps taps", taps <= 1)
    }

    @Test fun sendFilesTakesOneTapAndThePicker() {
        val record = show(AppState(snapshot = Snapshot(peers = listOf(pc, laptop)), running = true))
        compose.onAllNodesWithText("Send files")[0].tap()
        assertEquals(listOf("pc"), record.picked)
        assertTrue("$taps taps", taps <= 1)
    }

    @Test fun sendALinkTakesTwoTapsAndAPaste() {
        val record = show(AppState(snapshot = Snapshot(peers = listOf(pc, laptop)), running = true))
        compose.onNodeWithText("Work PC").tap()
        compose.onNode(hasSetTextAction()).performTextInput("https://example.com/recipe")
        compose.onNodeWithContentDescription("Send link").tap()
        assertEquals(listOf("sendText" to mapOf("peerId" to "pc", "text" to "https://example.com/recipe", "kind" to "link")), record.commands)
        assertTrue("$taps taps", taps <= 2)
    }

    /** One tap from the notification's Open; in the app it is the device, then Open. */
    @Test fun openingAReceivedFileTakesTwoTapsInTheApp() {
        val record = show(AppState(snapshot = Snapshot(peers = listOf(pc, laptop), transfers = listOf(received)), running = true))
        compose.onNodeWithText("Work PC").tap()
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Open"))
        compose.onNodeWithText("Open").tap()
        assertEquals(listOf("got"), record.opened)
        assertTrue("$taps taps", taps <= 2)
    }

    /** Add device › Scan code, then the scan: the phone consents on its own, so nothing else is tapped. */
    @Test fun addingAPcByScanningItsCodeTakesTwoTaps() {
        val state = mutableStateOf(AppState(snapshot = Snapshot(peers = listOf(laptop)), running = true))
        val record = Record()
        compose.setContent { OneConnectTheme { Screen(state.value, record) } }
        compose.onNode(hasText("Add device") or hasContentDescription("Add device")).tap()
        compose.onNodeWithText("Scan code").tap()
        compose.onNodeWithText("Camera images stay on this phone.").assertIsDisplayed()
        // The scanner returned a code and the engine connected to the PC it names.
        val request = PairingRequest("scan", "pc", "Work PC", "01234 56789", approvedLocally = true, fromCode = true)
        compose.runOnIdle {
            state.value = state.value.copy(snapshot = state.value.snapshot.copy(peers = listOf(laptop, pc.copy(paired = false)), pairingRequests = listOf(request)),
                outgoingConnection = OutgoingConnection(1, "", ConnectReceipt("pc", "session", "scan", false), fromScan = true))
                .withPairingSnapshot(state.value.snapshot.copy(peers = listOf(laptop, pc.copy(paired = false)), pairingRequests = listOf(request)))
        }
        compose.onNodeWithText("Waiting for Work PC…").assertIsDisplayed()
        compose.onNodeWithText("Codes match").assertDoesNotExist()
        compose.onNodeWithText("Add").assertDoesNotExist()
        assertTrue("$taps taps", taps <= 2)
        assertTrue(record.commands.isEmpty())
    }

    /** One pane: the device is pushed and Back returns to the list. Two panes (≥ 840 dp): side by side. */
    @Test fun devicesFollowTheWindowWidth() {
        val context = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
        val wide = context.resources.configuration.screenWidthDp >= 840
        show(AppState(snapshot = Snapshot(peers = listOf(pc, laptop)), running = true))
        compose.onNodeWithText("Work PC").performClick()
        compose.onNodeWithContentDescription("Work PC settings").assertIsDisplayed()
        if (wide) {
            compose.onNodeWithText("Laptop").assertIsDisplayed()
            compose.onNodeWithContentDescription("Back").assertDoesNotExist()
        } else {
            compose.onNodeWithText("Laptop").assertDoesNotExist()
            compose.onNodeWithText("Activity").assertDoesNotExist()
            // Apps targeting API 36+ get gesture and button Back through the back dispatcher.
            compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
            compose.onNodeWithText("Laptop").assertIsDisplayed()
            compose.onNodeWithContentDescription("Work PC settings").assertDoesNotExist()
            compose.onNodeWithText("Work PC").performClick()
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Laptop").assertIsDisplayed()
        }
    }

    @Test fun mainScreensPassTheAccessibilityChecks() {
        compose.enableAccessibilityChecks()
        val record = show(AppState(snapshot = Snapshot(peers = listOf(pc, laptop, Peer("tab", "Galaxy Tab", platform = "android", deviceType = "tablet", online = true)),
            transfers = listOf(received)), running = true))
        compose.onAllNodes(isRoot()).tryPerformAccessibilityChecks()
        compose.onNodeWithText("Work PC").performClick()
        compose.onAllNodes(isRoot()).tryPerformAccessibilityChecks()
        compose.onNodeWithContentDescription("Work PC settings").performClick()
        compose.onAllNodes(isRoot()).tryPerformAccessibilityChecks()
        assertTrue(record.commands.isEmpty())
    }

    @Test fun activityAndSettingsPassTheAccessibilityChecks() {
        compose.enableAccessibilityChecks()
        show(AppState(snapshot = Snapshot(peers = listOf(pc), transfers = listOf(received),
            messages = listOf(ReceivedMessage("m", "pc", "https://example.com", kind = "link", receivedAt = 2))), running = true))
        compose.onNode(hasText("Activity") and hasClickAction()).performClick()
        compose.onAllNodes(isRoot()).tryPerformAccessibilityChecks()
        compose.onNode(hasText("Settings") and hasClickAction()).performClick()
        compose.onAllNodes(isRoot()).tryPerformAccessibilityChecks()
        compose.onNode(hasText("Devices") and hasClickAction()).performClick()
        compose.onNode(hasText("Add device") or hasContentDescription("Add device")).performClick()
        // The sheet scrolls; a control cut off by its lower edge would be measured by what shows of it.
        compose.onNodeWithText("Other ways").performScrollTo()
        compose.onAllNodes(isRoot()).tryPerformAccessibilityChecks()
    }
}
