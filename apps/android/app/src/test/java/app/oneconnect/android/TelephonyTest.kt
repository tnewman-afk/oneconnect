package app.oneconnect.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TelephonyTest {
    @Test fun callsMissedCallsAndConversationsAreRecognisedFromTheirNotifications() {
        assertEquals("call", Telephony.kindOf("call", false))
        assertEquals("missedCall", Telephony.kindOf("missed_call", false))
        assertEquals("message", Telephony.kindOf("msg", false))
        // A chat app that sets no category still uses MessagingStyle.
        assertEquals("message", Telephony.kindOf(null, true))
        assertNull(Telephony.kindOf("email", false))
        assertNull(Telephony.kindOf(null, false))
    }

    @Test fun onlyACallsOngoingNotificationIsShared() {
        assertTrue(Telephony.shownWhileOngoing("call"))
        assertFalse(Telephony.shownWhileOngoing("transport"))
        assertFalse(Telephony.shownWhileOngoing(null))
    }

    @Test fun aCallIsIncomingWhileItRingsAndOngoingOnceAnswered() {
        assertEquals("incoming", Telephony.callType(1, false))
        assertEquals("incoming", Telephony.callType(3, false))
        assertEquals("ongoing", Telephony.callType(2, true))
        // Older dialers without CallStyle: the audio mode decides.
        assertEquals("incoming", Telephony.callType(0, true))
        assertEquals("ongoing", Telephony.callType(0, false))
    }

    @Test fun contactNamesOnlyReplaceBareNumbers() {
        assertTrue(Telephony.looksLikeNumber("+44 7700 900123"))
        assertTrue(Telephony.looksLikeNumber("(555) 010-4477"))
        assertFalse(Telephony.looksLikeNumber("Sam"))
        assertFalse(Telephony.looksLikeNumber("Mum 2"))
        assertFalse(Telephony.looksLikeNumber("12"))
        assertFalse(Telephony.looksLikeNumber(""))
    }
}
