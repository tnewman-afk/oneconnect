package app.oneconnect.android

import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** Once dispatch succeeds, Rust owns the source's lifetime until a terminal event or engine stop. */
internal class OutgoingFileStore {
    private val files = ConcurrentHashMap<String, File>()

    fun accept(transferId: String, source: File) { files[transferId] = source }

    fun completeFrom(transfers: List<Transfer>) {
        // Never infer completion from absence: this snapshot may predate a newly dispatched job.
        transfers.filter { it.isFinished() }.forEach { transfer -> files.remove(transfer.id)?.let(::removeSource) }
    }

    fun engineStopped() {
        files.values.forEach(::removeSource)
        files.clear()
    }

    private fun removeSource(file: File) { file.delete(); file.parentFile?.delete() }

    companion object {
        /** Cold-start only, before a native engine exists. Visit bounded UUID directories; never recurse or follow links. */
        fun clearAbandoned(root: File, maximumDirectories: Int = 256) {
            if (!root.isDirectory || Files.isSymbolicLink(root.toPath())) return
            val rootPath = root.canonicalFile.toPath()
            var visited = 0
            Files.newDirectoryStream(rootPath).use { entries ->
                for (directory in entries) {
                    val name = directory.fileName.toString()
                    val generated = runCatching { UUID.fromString(name).toString() == name }.getOrDefault(false)
                    if (!generated || !Files.isDirectory(directory, LinkOption.NOFOLLOW_LINKS)) continue
                    if (visited++ >= maximumDirectories) break
                    if (directory.toFile().canonicalFile.parentFile != root.canonicalFile) continue
                    // The app stages a single regular file in each generated directory.
                    // Unknown subdirectories and symlinks are deliberately left alone.
                    var filesVisited = 0
                    Files.newDirectoryStream(directory).use { sources ->
                        for (source in sources) {
                            if (filesVisited++ >= 4) break
                            if (Files.isRegularFile(source, LinkOption.NOFOLLOW_LINKS) && source.parent == directory) runCatching { Files.delete(source) }
                        }
                    }
                    runCatching { Files.delete(directory) }
                }
            }
        }
    }
}
