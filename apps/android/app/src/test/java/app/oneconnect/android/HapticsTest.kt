package app.oneconnect.android

import android.view.HapticFeedbackConstants
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HapticsTest {
    @Test fun acceptingAndDownloadingConfirmDecliningRejectsAndSwitchesPlayTheirOwn() {
        assertEquals(Haptics.Kind.CONFIRM, Haptics.forCommand("downloadSharedFile", emptyList()))
        assertEquals(Haptics.Kind.CONFIRM, Haptics.forCommand("answerFileOffer", listOf("accept" to "true")))
        assertEquals(Haptics.Kind.REJECT, Haptics.forCommand("answerFileOffer", listOf("accept" to "false")))
        assertEquals(Haptics.Kind.REJECT, Haptics.forCommand("rejectPairing", emptyList()))
        assertEquals(Haptics.Kind.CONFIRM, Haptics.forCommand("requestAction", listOf("active" to "true")))
        assertEquals(Haptics.Kind.TAP, Haptics.forCommand("testConnection", emptyList()))
        // The switch itself plays the toggle; the command adds nothing.
        assertNull(Haptics.forCommand("setPermission", emptyList()))
    }

    @Test fun olderAndroidVersionsGetTheNearestFeedback() {
        assertEquals(HapticFeedbackConstants.CONFIRM, Haptics.constant(Haptics.Kind.CONFIRM, 33))
        assertEquals(HapticFeedbackConstants.VIRTUAL_KEY, Haptics.constant(Haptics.Kind.CONFIRM, 29))
        assertEquals(HapticFeedbackConstants.TOGGLE_ON, Haptics.constant(Haptics.Kind.TOGGLE_ON, 34))
        assertEquals(HapticFeedbackConstants.VIRTUAL_KEY, Haptics.constant(Haptics.Kind.TOGGLE_OFF, 33))
    }
}
