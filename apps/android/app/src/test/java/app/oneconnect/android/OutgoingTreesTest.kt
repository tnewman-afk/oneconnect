package app.oneconnect.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import kotlinx.coroutines.runBlocking
import java.io.File
import java.nio.file.Files
import org.junit.Test

class OutgoingTreesTest {
    @Test fun stagingEnforcesAvailableSpaceAndNeverOverwritesAnotherPick() = runBlocking {
        val root = Files.createTempDirectory("oneconnect-staging").toFile()
        try {
            val target = File(root, OutgoingTrees.safe("a:b"))
            assertEquals(3L, OutgoingTrees.copyFile("one".byteInputStream(), target, 3))
            val duplicate = File(root, OutgoingTrees.safe("a?b"))
            assertTrue(runCatching { OutgoingTrees.copyFile("two".byteInputStream(), duplicate, 3) }.exceptionOrNull() is UiTextException)
            assertEquals("one", target.readText())
            val tooBig = File(root, "other")
            assertTrue(runCatching { OutgoingTrees.copyFile("large".byteInputStream(), tooBig, 4) }.exceptionOrNull() is UiTextException)
            assertEquals(0L, tooBig.length())
        } finally { root.deleteRecursively() }
    }

    @Test fun stagedNamesStayOneSafeSegment() {
        assertEquals("Holiday photos", OutgoingTrees.safe("Holiday photos"))
        assertEquals("a_b_c", OutgoingTrees.safe("a/b\\c"))
        assertEquals("notes", OutgoingTrees.safe("notes. "))
        assertEquals("file", OutgoingTrees.safe("   "))
        assertEquals("tab_name", OutgoingTrees.safe("tab\tname"))
    }
}
