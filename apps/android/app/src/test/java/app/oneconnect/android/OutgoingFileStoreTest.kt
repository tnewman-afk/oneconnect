package app.oneconnect.android

import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.util.UUID

class OutgoingFileStoreTest {
    @Test fun restartKeepsOnlyDispatchedCopiesAndReleasesThemOnCompletion() {
        val root = Files.createTempDirectory("oneconnect-recovery").toFile()
        try {
            fun stage() = File(root, UUID.randomUUID().toString()).apply { mkdirs() }
            val photo = File(stage(), "photo.jpg").apply { writeText("image") }
            val folder = File(stage(), "Trip").apply { mkdirs() }
            val inside = File(folder, "beach.jpg").apply { writeText("photo") }
            val abandoned = File(stage(), "incomplete.zip").apply { writeText("partial") }
            val unrelated = File(root, "other-cache").apply { writeText("keep") }
            val store = OutgoingFileStore()
            store.recover(root, mapOf("one" to photo.path, "two" to folder.path, "bad" to unrelated.path))
            assertFalse(abandoned.exists())
            assertTrue(photo.exists() && inside.exists())
            store.completeFrom(listOf(Transfer("one", "p", "photo.jpg", status = "complete")))
            assertFalse(photo.exists())
            assertTrue(inside.exists())
            store.engineStopped()
            assertFalse(folder.exists())
            assertTrue(unrelated.exists())
        } finally { root.deleteRecursively() }
    }

    @Test fun anOlderSnapshotCannotDeleteANewlyDispatchedSource() {
        val root = Files.createTempDirectory("oneconnect-outgoing").toFile()
        try {
            val source = File(File(root, UUID.randomUUID().toString()).apply { mkdirs() }, "photo.jpg").apply { writeBytes(byteArrayOf(1, 2, 3)) }
            val oldSnapshot = emptyList<Transfer>()
            val store = OutgoingFileStore()
            // A refresh captured oldSnapshot; a new send then obtained ownership before refresh resumed.
            store.accept("new-job", source)
            store.completeFrom(oldSnapshot)
            assertTrue("The Rust job must still be able to reopen its source", source.isFile)
            store.completeFrom(listOf(Transfer("new-job", "peer", source.name, status = "hashing")))
            assertTrue(source.isFile)
            store.completeFrom(listOf(Transfer("new-job", "peer", source.name, status = "complete")))
            assertFalse(source.exists())
            assertFalse(source.parentFile!!.exists())
        } finally { root.deleteRecursively() }
    }

    @Test fun coldStartCleanupOnlyTouchesGeneratedDirectoriesAndDoesNotRecurse() {
        val root = Files.createTempDirectory("oneconnect-outgoing").toFile()
        try {
            val abandoned = File(File(root, UUID.randomUUID().toString()).apply { mkdirs() }, "partial.jpg").apply { writeText("partial") }
            val unrelated = File(File(root, "other-cache").apply { mkdirs() }, "keep.txt").apply { writeText("keep") }
            val nested = File(File(File(root, UUID.randomUUID().toString()).apply { mkdirs() }, "unexpected").apply { mkdirs() }, "keep.txt").apply { writeText("keep") }
            OutgoingFileStore.clearAbandoned(root)
            assertFalse(abandoned.exists())
            assertFalse(abandoned.parentFile!!.exists())
            assertTrue(unrelated.isFile)
            assertTrue(nested.isFile)
        } finally { root.deleteRecursively() }
    }

    @Test fun stoppingTheEngineReleasesOwnedSources() {
        val root = Files.createTempDirectory("oneconnect-outgoing").toFile()
        try {
            val file = File(File(root, UUID.randomUUID().toString()).apply { mkdirs() }, "file.bin").apply { writeText("data") }
            val store = OutgoingFileStore()
            store.accept("job", file)
            store.engineStopped()
            assertFalse(file.exists())
        } finally { root.deleteRecursively() }
    }
}
