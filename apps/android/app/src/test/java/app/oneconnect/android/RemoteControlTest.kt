package app.oneconnect.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteControlTest {
    @Test fun pointerStepsAreBoundedSoOneMessageCantFlingTheCursor() {
        assertEquals(12f, RemoteControl.step(12.0))
        assertEquals(2000f, RemoteControl.step(1e9))
        assertEquals(-2000f, RemoteControl.step(-1e9))
        assertEquals(0f, RemoteControl.step(null))
    }

    @Test fun remoteKeysDontOverlapWhatTheKeyboardTypes() {
        assertTrue("back" in RemoteControl.REMOTE_KEYS)
        // The keyboard keeps arrows and Enter while a field is being typed in.
        for (key in listOf("left", "right", "up", "down", "enter", "backspace")) assertFalse(key in RemoteControl.REMOTE_KEYS)
        for (key in RemoteControl.REMOTE_KEYS) assertEquals(null, RemoteKeyboard.keyCode(key))
    }
}
