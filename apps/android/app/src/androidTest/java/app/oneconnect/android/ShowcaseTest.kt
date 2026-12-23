package app.oneconnect.android

import android.graphics.Bitmap
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.serialization.json.Json
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.File

/**
 * Draws the main screens over made-up devices, in both themes, and keeps a
 * picture of each in files/showcase to look at. It fails if one can't draw.
 */
class ShowcaseTest {
    @get:Rule val compose = createAndroidComposeRule<androidx.activity.ComponentActivity>()
    private val now = System.currentTimeMillis() / 1000
    private val can = listOf("files.folders", "ring", "lock", "awake", "open", "input", "input.share", "commands", "commands.share", "volume", "folders").associateWith { 1 }
    private val pc = Peer("pc", "Studio PC", platform = "windows", deviceType = "desktop", address = "192.168.1.10:45454", paired = true, online = true, rttMs = 4, via = "lan",
        permissions = PeerPermissions(shareBattery = true, syncClipboard = true, shareMedia = true, ringDevice = true), capabilities = can,
        grantsFromPeer = listOf("files", "text", "battery", "clipboard", "media", "library", "input", "commands", "ring", "lock", "awake", "open"))
    private val laptop = Peer("laptop", "Travel laptop", platform = "linux", deviceType = "laptop", address = "192.168.1.31:45454", paired = true, lastSeen = now - 7_300,
        presence = "asleep", capabilities = can, grantsFromPeer = listOf("files", "text"))
    private val tablet = Peer("tablet", "Galaxy Tab", platform = "android", deviceType = "tablet", address = "192.168.1.40:45454", online = true)
    private fun json(text: String) = Json.parseToJsonElement(text)
    private val full = Snapshot(
        localDevice = LocalDevice("me", "Alex\u2019s Pixel"), peers = listOf(pc, laptop, tablet), discoveryRunning = true, groups = listOf(DeviceGroup("g", "My devices", listOf("pc", "laptop"))),
        transfers = listOf(
            Transfer("t0", "pc", "Lake weekend.mp4", 912_000_000, 540_000_000, "send", "sending", startedAt = now - 40),
            Transfer("t1", "pc", "Boarding pass.pdf", 214_000, 214_000, "receive", "complete", startedAt = now - 900),
            Transfer("t2", "pc", "IMG_20261221.jpg", 4_800_000, 4_800_000, "send", "complete", startedAt = now - 90_000)),
        messages = listOf(
            ReceivedMessage("m1", "pc", "Gate changed to B14, boarding at 18:40", receivedAt = now - 300),
            ReceivedMessage("m2", "pc", "https://www.openstreetmap.org/directions", kind = "link", receivedAt = now - 200, direction = "send", delivery = "opened")),
        media = listOf(RemoteMedia("pc", MediaStatus("s", "Weightless", "Marconi Union", true, 94_000, 480_000, listOf("pause", "next", "previous", "seek")), now)),
        channels = listOf(
            ChannelState("pc/volume/output", "pc", "volume", "output", json("""{"level":62,"muted":false}""")),
            ChannelState("pc/folders/roots", "pc", "folders", "roots", json("""{"items":[{"id":"a","name":"Pictures"}]}""")),
            ChannelState("pc/commands/list", "pc", "commands", "list", json("""{"items":[{"id":"sleep","confirm":true},{"id":"c","name":"Backup","confirm":true}]}"""))))

    private fun save(name: String) {
        compose.waitForIdle()
        val target = File(InstrumentationRegistry.getInstrumentation().targetContext.filesDir, "showcase").apply { mkdirs() }.resolve("$name.png")
        val picture = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: compose.onRoot().captureToImage().asAndroidBitmap()
        target.outputStream().use { assertTrue(picture.compress(Bitmap.CompressFormat.PNG, 100, it)) }
    }

    private fun tour(theme: String, dark: Boolean) {
        val state = mutableStateOf(AppState(snapshot = Snapshot(localDevice = full.localDevice, discoveryRunning = true, peers = listOf(tablet)), running = true))
        compose.setContent {
            OneConnectTheme(dark) {
                OneConnectScreen(state.value, theme = if (dark) ThemeChoice.DARK else ThemeChoice.LIGHT, motion = false, onCommand = { _, _ -> }, onSendText = { _, _ -> }, onPickFile = { }, onClipboard = { "" }, onCopy = { },
                    onReceivedFile = { }, onSaveReceivedFile = { }, onRename = { }, onRunningChange = { }, onNotifications = { }, onThemeChange = { }, onMotionChange = { }, onShareTo = { }, onDiscardShare = { }, onClearMessage = { }, savedToDownloads = { true })
            }
        }
        save("$theme-1-empty")
        compose.runOnIdle { state.value = state.value.copy(snapshot = full) }
        save("$theme-2-devices")
        compose.onNodeWithContentDescription("Open Studio PC", substring = true).performClick()
        save("$theme-3-device")
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Gate changed", substring = true))
        save("$theme-4-recent")
        compose.onNode(hasScrollToIndexAction()).performScrollToIndex(0)
        compose.onNode(hasText("Touchpad") and hasClickAction()).performScrollTo().performClick()
        save("$theme-5-touchpad")
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNode(hasText("Media") and hasClickAction()).performScrollTo().performClick()
        save("$theme-6-media")
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithContentDescription("Studio PC settings").performClick()
        save("$theme-7-permissions")
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNode(hasText("Settings") and hasClickAction()).performClick()
        save("$theme-8-settings")
        compose.onNode(hasText("Devices") and hasClickAction()).performClick()
        compose.onNodeWithText("Add device").performClick()
        save("$theme-9-add")
    }

    @Test fun everyMainScreenInTheDark() = tour("dark", true)
    @Test fun everyMainScreenInTheLight() = tour("light", false)
}
