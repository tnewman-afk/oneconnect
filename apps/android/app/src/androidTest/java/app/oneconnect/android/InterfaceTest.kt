package app.oneconnect.android

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class InterfaceTest {
    @get:Rule val compose = createComposeRule()

    @Test fun pairingShowsCodeAndRequiresAnExplicitDecision() {
        val actions = mutableListOf<String>()
        compose.setContent {
            OneConnectTheme {
                screen(AppState(snapshot = Snapshot(pairingRequests = listOf(PairingRequest("r", "p", "Laptop", "01234 56789"))), running = true)) { action -> actions += action }
            }
        }
        compose.onNodeWithText("01234 56789").assertIsDisplayed()
        compose.onNodeWithText("Codes match").assertIsDisplayed()
        assertEquals(emptyList<String>(), actions)
        compose.onNodeWithText("Reject").performClick()
        assertEquals(listOf("rejectPairing"), actions)
    }

    @Test fun emptyDevicesNeverClaimsAConnection() {
        compose.setContent { OneConnectTheme { screen(AppState(running = true)) { } } }
        compose.onNodeWithText("0 connected · Nearby discovery unavailable").assertExists()
    }

    @androidx.compose.runtime.Composable
    private fun screen(state: AppState, onAction: (String) -> Unit) {
        OneConnectScreen(state, dark = true, motion = false, onCommand = { action, _ -> onAction(action) }, onSendText = { _, _ -> }, onPickFile = { },
            onClipboard = { "" }, onCopy = { }, onReceivedFile = { }, onSaveReceivedFile = { }, onRename = { }, onRunningChange = { }, onNotifications = { }, onThemeChange = { },
            onMotionChange = { }, onShareTo = { }, onDiscardShare = { }, onClearMessage = { })
    }
}
