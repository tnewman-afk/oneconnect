package app.oneconnect.android

import org.junit.Assert.assertEquals
import org.junit.Test

class OutgoingTreesTest {
    @Test fun stagedNamesStayOneSafeSegment() {
        assertEquals("Holiday photos", OutgoingTrees.safe("Holiday photos"))
        assertEquals("a_b_c", OutgoingTrees.safe("a/b\\c"))
        assertEquals("notes", OutgoingTrees.safe("notes. "))
        assertEquals("file", OutgoingTrees.safe("   "))
        assertEquals("tab_name", OutgoingTrees.safe("tab\tname"))
    }
}
