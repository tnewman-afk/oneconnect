package app.oneconnect.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import android.text.InputType

class RemoteControlTest {
    @Test fun inputRequiresTheLiveGrantOnAnUnlockedActiveDevice() {
        val peer = Peer("pc", "PC", paired = true, online = true, permissions = PeerPermissions(remoteInput = true))
        fun stateOf(p: Peer) = AppState(snapshot = Snapshot(peers = listOf(p)), running = true)
        val state = stateOf(peer)
        assertTrue(RemoteControl.allowed(state, "pc", interactive = true, locked = false))
        assertFalse(RemoteControl.allowed(state, "other", true, false))
        assertFalse(RemoteControl.allowed(state, "pc", true, true))
        assertFalse(RemoteControl.allowed(state, "pc", false, false))
        assertFalse(RemoteControl.allowed(state.copy(running = false), "pc", true, false))
        for (p in listOf(peer.copy(online = false), peer.copy(paired = false), peer.copy(permissions = PeerPermissions()))) {
            assertFalse(RemoteControl.allowed(stateOf(p), "pc", true, false))
        }
    }

    @Test fun passwordAndPinFieldsDeclineRemoteTyping() {
        assertTrue(RemoteKeyboard.supported(InputType.TYPE_CLASS_TEXT))
        assertTrue(RemoteKeyboard.supported(InputType.TYPE_CLASS_NUMBER))
        assertFalse(RemoteKeyboard.supported(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD))
        for (variation in listOf(InputType.TYPE_TEXT_VARIATION_PASSWORD, InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)) {
            assertFalse(RemoteKeyboard.supported(InputType.TYPE_CLASS_TEXT or variation or InputType.TYPE_TEXT_FLAG_MULTI_LINE))
        }
    }

    @Test fun pointerStepsAreBoundedSoOneMessageCantFlingTheCursor() {
        assertEquals(12f, RemoteControl.step(12.0))
        assertEquals(2000f, RemoteControl.step(1e9))
        assertEquals(-2000f, RemoteControl.step(-1e9))
        assertEquals(0f, RemoteControl.step(null))
        assertEquals(0f, RemoteControl.step(Double.NaN))
        assertEquals(0f, RemoteControl.step(Double.POSITIVE_INFINITY))
    }

    @Test fun remoteKeysDontOverlapWhatTheKeyboardTypes() {
        assertTrue("back" in RemoteControl.REMOTE_KEYS)
        // The keyboard keeps arrows and Enter while a field is being typed in.
        for (key in listOf("left", "right", "up", "down", "enter", "backspace")) assertFalse(key in RemoteControl.REMOTE_KEYS)
        for (key in RemoteControl.REMOTE_KEYS) assertEquals(null, RemoteKeyboard.keyCode(key))
    }
}
