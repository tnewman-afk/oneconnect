package app.oneconnect.android

import kotlinx.serialization.decodeFromString
import kotlinx.serialization.json.decodeFromJsonElement
import org.junit.Assert.*
import org.junit.Test

class ModelsTest {
    @Test fun activityIsOneTimelineOldestFirstPerDevice() {
        val snapshot = Snapshot(
            transfers = listOf(Transfer("t1", "pc", "report.pdf", direction = "send", startedAt = 100), Transfer("t2", "pc", "old.pdf"), Transfer("t3", "tablet", "x.png", startedAt = 50)),
            messages = listOf(ReceivedMessage("m1", "pc", "Hi", receivedAt = 150), ReceivedMessage("m2", "pc", "Earlier", receivedAt = 90, direction = "send")),
        )
        assertEquals(listOf("m2", "t1", "m1", "t2"), snapshot.activity("pc").map { it.id })
        assertEquals(listOf(false, false, true, false), snapshot.activity("pc").map { it.incoming })
        assertEquals(5, snapshot.activity().size)
    }
    @Test fun aFolderIsOneActivityEntryAndKeepsItsPathInDownloads() {
        val snapshot = Snapshot(transfers = listOf(
            Transfer("f", "pc", "Holiday", status = "complete", startedAt = 1, folder = "f"),
            Transfer("c1", "pc", "Holiday/beach.jpg", status = "complete", startedAt = 2, folder = "f"),
            Transfer("c2", "pc", "Holiday/day 2/map.png", status = "complete", startedAt = 3, folder = "f"),
            Transfer("plain", "pc", "report.pdf", status = "complete", startedAt = 4),
        ))
        assertEquals(listOf("f", "plain"), snapshot.activity("pc").map { it.id })
        assertTrue(snapshot.transfers[0].isFolder && !snapshot.transfers[0].inFolder)
        assertTrue(snapshot.transfers[2].inFolder && !snapshot.transfers[3].inFolder && !snapshot.transfers[3].isFolder)
        assertEquals("Download/OneConnect/Holiday/day 2", ReceivedFiles.downloadsPath("Holiday/day 2/map.png"))
        assertEquals("Download/OneConnect", ReceivedFiles.downloadsPath("report.pdf"))
        val wire = wireJson.decodeFromString<Transfer>("""{"id":"c1","peerId":"pc","fileName":"Holiday/beach.jpg","folder":"f"}""")
        assertEquals("f", wire.folder)
    }
    @Test fun theKeyboardTypesCleanTextAndOnlyKnownKeys() {
        assertEquals("hi\nthere", RemoteKeyboard.clean("hi\nthe\u0007re"))
        assertEquals(500, RemoteKeyboard.clean("x".repeat(600)).length)
        assertEquals(android.view.KeyEvent.KEYCODE_ENTER, RemoteKeyboard.keyCode("enter"))
        assertEquals(android.view.KeyEvent.KEYCODE_DPAD_LEFT, RemoteKeyboard.keyCode("left"))
        assertNull(RemoteKeyboard.keyCode("alt+f4"))
        // A phone may let a PC type on it; quick actions stay a PC's.
        assertTrue("input" in PHONE_GRANTS && "commands" !in PHONE_GRANTS)
    }
    @Test fun theLowBatteryAutomationSpeaksOncePerDrop() {
        val on = PeerPermissions(alertLowBattery = true)
        fun laptop(level: Int, charging: Boolean = false, permissions: PeerPermissions = on) =
            Peer("pc", "Laptop", paired = true, permissions = permissions, battery = RemoteBattery(level, charging, 1))
        assertEquals(14, lowBatteryNow(laptop(20), laptop(14)))
        assertNull(lowBatteryNow(laptop(14), laptop(12)))
        assertNull(lowBatteryNow(laptop(20), laptop(14, charging = true)))
        assertNull(lowBatteryNow(laptop(20), laptop(14, permissions = PeerPermissions())))
        assertEquals(10, lowBatteryNow(null, laptop(10)))
    }
    @Test fun doNotDisturbIsAnyFilterButAll() {
        assertEquals(false, StatusObserver.isQuiet(android.app.NotificationManager.INTERRUPTION_FILTER_ALL))
        assertEquals(true, StatusObserver.isQuiet(android.app.NotificationManager.INTERRUPTION_FILTER_PRIORITY))
        assertEquals(true, StatusObserver.isQuiet(android.app.NotificationManager.INTERRUPTION_FILTER_NONE))
        assertNull(StatusObserver.isQuiet(android.app.NotificationManager.INTERRUPTION_FILTER_UNKNOWN))
    }
    @Test fun grantsAndTrustDefaultsFollowThePlan() {
        val peer = Peer("pc", "PC", grantsFromPeer = listOf("files", "media"))
        assertEquals(true, peer.allows("media"))
        assertEquals(false, peer.allows("library"))
        assertNull(Peer("old", "Old").allows("files"))
        assertEquals(setOf("files", "text", "battery", "clipboard", "media", "ring", "status"), trustDefaults(true).filterValues { it }.keys)
        assertEquals(setOf("files", "text"), trustDefaults(false).filterValues { it }.keys)
        assertTrue(PeerPermissions(shareMedia = true).allows("media"))
        // Only a device that shares its status offers it; a PC never does.
        assertTrue(Peer("p", "Phone", capabilities = mapOf("status.share" to 1)).supports("status"))
        assertFalse(Peer("pc", "PC", capabilities = mapOf("status" to 1)).supports("status"))
        assertTrue("status" in PHONE_GRANTS)
        // A PC offers its touchpad and quick actions; a phone offers typing (its OneConnect keyboard) but never quick actions.
        val pc = Peer("pc", "PC", capabilities = mapOf("input" to 1, "input.share" to 1, "commands.share" to 1))
        assertTrue(pc.supports("input") && pc.supports("commands"))
        assertFalse(Peer("p", "Phone", capabilities = mapOf("input" to 1)).supports("input"))
        assertTrue("input" in PHONE_GRANTS && "commands" !in PHONE_GRANTS)
    }
    @Test fun aPcsQuickActionsAndSharedStateAreRead() {
        val body = kotlinx.serialization.json.Json.parseToJsonElement("""{"items":[{"id":"lock","confirm":false},{"id":"custom:0","name":"Backup","confirm":true}]}""")
        val snapshot = Snapshot(channels = listOf(ChannelState("pc/commands/list", "pc", "commands", "list", body)))
        assertEquals(listOf(PcCommand("lock", null, false), PcCommand("custom:0", "Backup", true)), snapshot.pcCommands("pc"))
        assertEquals(UiText.Raw("Backup"), commandLabel(snapshot, "pc", "custom:0"))
        assertTrue(snapshot.pcCommands("other").isEmpty())
    }
    @Test fun linksAreDetectedNotChosen() {
        assertTrue(isLink(" https://example.com/a?b "))
        assertFalse(isLink("example.com"))
        assertFalse(isLink("see https://example.com"))
        assertFalse(isLink("javascript:alert(1)"))
        assertTrue(shareableText("a".repeat(32_768)))
        assertFalse(shareableText("😊".repeat(8193)))
    }
    @Test fun snapshotPreservesPairingCodeAndDeniesDefaultTrust() {
        val snapshot = wireJson.decodeFromJsonElement<Snapshot>(wireJson.parseToJsonElement("""{"localDevice":{"id":"phone","name":"Phone","platform":"android","port":45454},"peers":[{"id":"pc","name":"PC"}],"pairingRequests":[{"id":"request","peerId":"pc","peerName":"PC","verificationCode":"012345"}],"futureField":true}"""))
        assertEquals("012345", snapshot.pairingRequests.single().verificationCode)
        assertFalse(snapshot.peers.single().paired)
        assertFalse(snapshot.peers.single().online)
        // Older engines omit fromCode, which keeps the code comparison.
        assertFalse(snapshot.pairingRequests.single().fromCode)
        val scanned = wireJson.decodeFromJsonElement<PairingRequest>(wireJson.parseToJsonElement("""{"id":"r","peerId":"pc","peerName":"PC","verificationCode":"0","fromCode":true}"""))
        assertTrue(scanned.fromCode)
    }
    @Test fun deviceTypesAreLabelledAsOnDesktop() {
        assertEquals(uiText(R.string.device_type_with_platform, uiText(R.string.platform_android), uiText(R.string.device_type_phone)), deviceTypeLabel("phone", "android"))
        assertEquals(uiText(R.string.device_type_desktop), deviceTypeLabel("desktop", ""))
        assertEquals(uiText(R.string.platform_linux), deviceTypeLabel("unknown", "Linux"))
        assertEquals(uiText(R.string.device_type_unknown), deviceTypeLabel(null, null))
    }
    @Test fun fileDisplayNamesCannotEscapeStagingFolder() {
        assertEquals("photo.jpg", safeFileName("../../photo.jpg"))
        assertEquals("photo.jpg", safeFileName("C:\\private\\photo.jpg"))
        assertEquals("Shared file", safeFileName(".."))
        assertFalse(safeFileName("file\u0000name").contains('\u0000'))
        assertEquals("_CON.txt", safeFileName("CON.txt"))
        assertTrue(safeFileName("猫".repeat(180)).toByteArray().size <= 220)
    }
    @Test fun manualAddressesRequireUsablePort() {
        assertEquals("192.168.1.2:45454", requireManualAddress(" 192.168.1.2:45454 "))
        assertEquals("[fd00::1]:45454", requireManualAddress("[fd00::1]:45454"))
        listOf("", "192.168.1.2", "host:0", "host:65536", "https://host:443", "hostname:123", "999.1.1.1:123").forEach {
            assertTrue(runCatching { requireManualAddress(it) }.isFailure)
        }
        // The person sees shared text, resolved where it is shown.
        val failure = runCatching { requireManualAddress("192.168.1.2") }.exceptionOrNull()!!
        assertEquals(uiText(R.string.phone_address_port), failure.toUiText(R.string.error_generic))
        assertEquals(UiText.Raw("engine words"), IllegalStateException("engine words").toUiText(R.string.error_generic))
    }
    @Test fun finishedTransferStatesStopTemporaryFileRetention() {
        assertTrue(Transfer("a", "b", "c", status = "complete").isFinished())
        assertTrue(Transfer("a", "b", "c", status = "cancelled").isFinished())
        assertFalse(Transfer("a", "b", "c", status = "hashing").isFinished())
    }
    @Test fun incomingPermissionsPreserveLegacyDefaultsAndDecodeExplicitBlocks() {
        val legacy = wireJson.decodeFromJsonElement<Peer>(wireJson.parseToJsonElement("""{"id":"legacy","name":"Laptop","paired":true}"""))
        assertTrue(legacy.permissions.receiveFiles)
        assertTrue(legacy.permissions.receiveText)
        assertFalse(legacy.permissions.shareBattery)
        assertNull(legacy.battery)
        val blocked = wireJson.decodeFromJsonElement<Peer>(wireJson.parseToJsonElement("""{"id":"current","name":"Laptop","paired":true,"permissions":{"receiveFiles":false,"receiveText":false}}"""))
        assertFalse(blocked.permissions.receiveFiles)
        assertFalse(blocked.permissions.receiveText)
    }
    @Test fun batterySnapshotDecodesExplicitOptInAndOptionalReadings() {
        val snapshot = wireJson.decodeFromJsonElement<Snapshot>(wireJson.parseToJsonElement("""{"localBattery":{"level":61,"charging":false},"peers":[{"id":"pc","name":"Laptop","paired":true,"online":true,"permissions":{"shareBattery":true},"battery":{"level":42,"charging":true,"updatedAt":12345}}]}"""))
        assertEquals(BatteryStatus(61, false), snapshot.localBattery)
        assertTrue(snapshot.peers.single().permissions.shareBattery)
        assertEquals(RemoteBattery(42, true, 12345), snapshot.peers.single().visibleBattery(nowSeconds = 12350))
        val empty = wireJson.decodeFromJsonElement<Snapshot>(wireJson.parseToJsonElement("""{}"""))
        assertNull(empty.localBattery)
    }
    @Test fun namesFollowTheEngineRule() {
        assertEquals("Pixel 9", validDeviceName("  Pixel 9 "))
        assertEquals("é".repeat(64), validDeviceName("é".repeat(64)))
        // Code points, not UTF-16 units: 64 emoji are 128 chars in Kotlin.
        assertEquals("😊".repeat(64), validDeviceName("😊".repeat(64)))
        assertNull(validDeviceName("😊".repeat(65)))
        assertNull(validDeviceName("   "))
        assertNull(validDeviceName("line\nbreak"))
    }
    @Test fun offlineDevicesSayWhenTheyWereLastSeen() {
        val now = 1_000_000L
        val peer = Peer("pc", "Laptop", paired = true, online = false, lastSeen = now - 7200)
        val offline = uiText(R.string.status_offline)
        val offlineSeen = uiText(R.string.status_with_seen, offline, uiText(R.string.status_seen_hours, 2L))
        assertEquals(offlineSeen, peer.status(running = true, now = now))
        assertEquals(uiText(R.string.status_connected), peer.copy(online = true).status(running = true, now = now))
        assertEquals(offlineSeen, peer.copy(online = true).status(running = false, now = now))
        assertEquals(offline, peer.copy(lastSeen = 0).status(running = true, now = now))
        assertEquals(uiText(R.string.nearby_title), peer.copy(paired = false).status(running = true, now = now))
        assertEquals(UiText.Plural(R.plurals.status_seen_days, 3), seenAgo(now - 3 * 86_400, now))
        assertEquals(uiText(R.string.status_seen_now), seenAgo(now - 59, now))
        val typed = wireJson.decodeFromJsonElement<Peer>(wireJson.parseToJsonElement("""{"id":"pc","name":"Laptop","deviceType":"laptop"}"""))
        assertEquals("laptop", typed.deviceType)
    }
    @Test fun themeChoiceDefaultsToMatchingTheSystem() {
        assertEquals(ThemeChoice.SYSTEM, ThemeChoice.from(null))
        assertEquals(ThemeChoice.LIGHT, ThemeChoice.from("light"))
        assertTrue(ThemeChoice.SYSTEM.isDark(system = true))
        assertFalse(ThemeChoice.SYSTEM.isDark(system = false))
    }
}
