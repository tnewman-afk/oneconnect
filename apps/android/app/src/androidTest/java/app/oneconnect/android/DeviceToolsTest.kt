package app.oneconnect.android

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Compose fixtures only; does not start connections or alter the phone's saved peers. */
class DeviceToolsTest {
    @get:Rule val compose = createComposeRule()
    private val peer = Peer("pc", "Test PC", platform = "windows", paired = true, online = true)
    @Test fun deviceNavigationKeepsItsContextAndClipboardUsesItsOwnAction() {
        val sent = mutableListOf<Pair<String, String>>()
        compose.setContent {
            OneConnectTheme { OneConnectScreen(AppState(Snapshot(peers = listOf(peer)), running = true), theme = ThemeChoice.DARK, motion = false,
                onCommand = { _, _ -> }, onSendText = { _, _ -> fail("Clipboard was sent as text") }, onPickFile = {},
                onClipboard = { "Test clipboard" }, onCopy = {}, onReceivedFile = {}, onSaveReceivedFile = {}, onRename = {},
                onRunningChange = {}, onNotifications = {}, onThemeChange = {}, onMotionChange = {}, onShareTo = {},
                onDiscardShare = {}, onClearMessage = {}, onSendClipboard = { id, text -> sent += id to text }) }
        }
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText(peer.name))
        compose.onNodeWithText(peer.name).performClick()
        compose.onNodeWithContentDescription("All devices").assertIsDisplayed()
        compose.onNodeWithText("Send clipboard").performScrollTo().performClick()
        compose.onNodeWithText("Send clipboard to Test PC").assertIsDisplayed()
        compose.onNodeWithText("Send", useUnmergedTree = true).performClick()
        assertEquals(listOf("pc" to "Test clipboard"), sent)
        compose.onNodeWithText("Media", useUnmergedTree = true).performClick()
        compose.onNodeWithText("No player available").assertIsDisplayed()
        compose.onNodeWithContentDescription("All devices").performClick()
        compose.onNodeWithText("Devices", useUnmergedTree = true).assertExists()
    }

    @Test fun mediaControlsUseTheExactPlayerAndSeekPosition() {
        val actions = mutableListOf<Map<String, String>>()
        val media = RemoteMedia("pc", MediaStatus("player", "Test video", "Test artist", true, 30000, 90000, listOf("play", "pause", "seek")), System.currentTimeMillis() / 1000)
        compose.setContent { OneConnectTheme { MediaPage(peer, AppState(Snapshot(peers = listOf(peer), media = listOf(media)), running = true)) { name, fields ->
            assertEquals("mediaCommand", name); actions += fields.toMap()
        } } }
        compose.onNodeWithContentDescription("Pause").performClick()
        assertEquals(mapOf("peerId" to "pc", "sessionId" to "player", "command" to "pause", "positionMs" to "0"), actions.last())
        compose.onNodeWithContentDescription("Forward 15 seconds").performClick()
        assertEquals("45000", actions.last()["positionMs"])
        compose.onNodeWithContentDescription("Next").assertIsNotEnabled()
    }
}
