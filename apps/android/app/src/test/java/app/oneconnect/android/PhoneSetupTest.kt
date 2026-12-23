package app.oneconnect.android

import android.Manifest
import org.junit.Assert.*
import org.junit.Test

class PhoneSetupTest {
    @Test fun recognisesMakersThatStopBackgroundApps() {
        assertEquals(Maker.XIAOMI, Maker.of("Xiaomi", "Redmi"))
        assertEquals(Maker.XIAOMI, Maker.of("Xiaomi", "POCO"))
        assertEquals(Maker.OPPO, Maker.of("OnePlus", "OnePlus"))
        assertEquals(Maker.OPPO, Maker.of("realme", "realme"))
        assertEquals(Maker.VIVO, Maker.of("vivo", "iQOO"))
        assertEquals(Maker.HUAWEI, Maker.of("HONOR", "HONOR"))
        assertEquals(Maker.SAMSUNG, Maker.of("samsung", "samsung"))
        assertEquals(Maker.OTHER, Maker.of("Google", "google"))
        assertEquals(Maker.OTHER, Maker.of("", ""))
    }

    @Test fun offersOnlyWhatThePhoneHas() {
        assertFalse(SetupItem.AUTOSTART in PhoneSetup.items(Maker.OTHER, 36))
        assertTrue(SetupItem.AUTOSTART in PhoneSetup.items(Maker.XIAOMI, 36))
        // Android 10 asks for neither notifications nor nearby devices.
        val old = PhoneSetup.items(Maker.OTHER, 29)
        assertFalse(SetupItem.NOTIFICATIONS in old || SetupItem.NEARBY in old)
        assertTrue(SetupItem.BATTERY in old)
        assertEquals(listOf(Manifest.permission.BLUETOOTH_CONNECT), PhoneSetup.permissions(SetupItem.NEARBY, 36))
        assertEquals(listOf(Manifest.permission.BLUETOOTH_CONNECT, LocalNetworkAccess.PERMISSION), PhoneSetup.permissions(SetupItem.NEARBY, 37))
        assertEquals(listOf(Manifest.permission.READ_EXTERNAL_STORAGE), PhoneSetup.permissions(SetupItem.PHOTOS, 32))
    }

    @Test fun xiaomiGetsItsOwnJobsAndOthersDoNot() {
        assertEquals(listOf(PhoneHelper.JOB_AUTOSTART), PhoneSetup.jobs(SetupItem.AUTOSTART, Maker.XIAOMI, 36))
        assertEquals(listOf(PhoneHelper.JOB_BATTERY, PhoneHelper.JOB_POWER_POLICY), PhoneSetup.jobs(SetupItem.BATTERY, Maker.XIAOMI, 36))
        assertEquals(listOf(PhoneHelper.JOB_BATTERY), PhoneSetup.jobs(SetupItem.BATTERY, Maker.SAMSUNG, 36))
        // No known way to switch it on for other makers: the person does it, with the right screen opened for them.
        assertTrue(PhoneSetup.jobs(SetupItem.AUTOSTART, Maker.OPPO, 36).isEmpty())
    }

    @Test fun remoteControlIsNeverSetUpWithoutBeingChosen() {
        assertFalse(SetupItem.REMOTE in PhoneSetup.recommended)
        assertEquals(SetupItem.entries.size - 1, PhoneSetup.recommended.size)
    }

    @Test fun onlyARealKeyboardIdReachesTheHelpersCommand() {
        assertTrue(PhoneHelper.keyboardId("com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME"))
        assertTrue(PhoneHelper.keyboardId("app.keyboard/.Service\$Inner"))
        listOf("", "keyboard", "a/b; reboot", "a/b c", "--user/0 x", "a/b\nc", "x".repeat(300) + "/y").forEach { assertFalse(it, PhoneHelper.keyboardId(it)) }
    }

    @Test fun restartsAtOnceThenLessAndLessOften() {
        val delays = (0..9).map(PhoneHelper::restartDelay)
        assertTrue(delays.first() <= 1_000)
        assertEquals(delays.sorted(), delays)
        assertEquals(300_000, delays.last())
    }

    @Test fun searchesForDevicesOnlyWhileOneIsMissing() {
        val here = Peer("a", "PC", paired = true, online = true)
        val away = Peer("b", "Laptop", paired = true)
        assertTrue(DiscoveryLock.searching(Snapshot()))
        assertTrue(DiscoveryLock.searching(Snapshot(peers = listOf(here, away))))
        assertFalse(DiscoveryLock.searching(Snapshot(peers = listOf(here))))
        assertFalse(DiscoveryLock.searching(Snapshot(peers = listOf(here, Peer("c", "Stranger", online = true)))))
    }

    @Test fun aCopyFromAnyAppReachesDevicesThatWereReadyAndIsNeverSentBack() {
        val sharing = Peer("pc", "PC", paired = true, online = true, permissions = PeerPermissions(syncClipboard = true))
        val private = Peer("other", "Other", paired = true, online = true)
        val changes = ClipboardChanges()
        // Nothing copied before the device was ready is sent to it.
        assertEquals(emptyList<String>(), changes.changed("before", listOf(sharing)))
        val fresh = ClipboardChanges()
        fresh.ready(listOf(sharing, private))
        assertEquals(listOf("pc"), fresh.changed("copied elsewhere", listOf(sharing, private)))
        assertEquals("the same text again is not a new copy", emptyList<String>(), fresh.changed("copied elsewhere", listOf(sharing, private)))
        fresh.received("from the PC")
        assertEquals(emptyList<String>(), fresh.changed("from the PC", listOf(sharing, private)))
    }
}
