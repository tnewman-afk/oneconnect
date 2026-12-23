package app.oneconnect.android

import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.SimpleFileVisitor
import java.nio.file.FileVisitResult
import java.nio.file.attribute.BasicFileAttributes
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** Once dispatch succeeds, Rust owns the source's lifetime until a terminal event or engine stop. */
internal class OutgoingFileStore {
    private val files = ConcurrentHashMap<String, File>()

    fun accept(transferId: String, source: File) { files[transferId] = source }

    /** Cold start only. The engine has already decrypted and filtered the
     * queue. Reattach only sources inside our private UUID directories.
     * Never take deletion targets directly from a native response. */
    fun recover(root: File, pending: Map<String, String>) {
        val base = root.toPath().toAbsolutePath()
        if (!Files.isDirectory(base, LinkOption.NOFOLLOW_LINKS)) return
        val retained = mutableSetOf<Path>()
        pending.forEach { (id, raw) ->
            val path = File(raw).toPath()
            val directory = path.parent ?: return@forEach
            if (directory.parent != base || !generated(directory) || path != path.normalize()) return@forEach
            if (!Files.isDirectory(directory, LinkOption.NOFOLLOW_LINKS) || Files.isSymbolicLink(path)) return@forEach
            retained.add(directory)
            accept(id, path.toFile())
        }
        Files.newDirectoryStream(base).use { entries ->
            for (entry in entries) {
                if (entry !in retained && generated(entry) && Files.isDirectory(entry, LinkOption.NOFOLLOW_LINKS)) {
                    removeTree(entry)
                }
            }
        }
    }

    fun completeFrom(transfers: List<Transfer>) {
        // Never infer completion from absence: this snapshot may predate a newly dispatched job.
        transfers.filter { it.isFinished() }.forEach { transfer -> files.remove(transfer.id)?.let(::removeSource) }
    }

    fun engineStopped() {
        files.values.forEach(::removeSource)
        files.clear()
    }

    private fun removeSource(file: File) {
        removeTree(file.toPath())
        file.parentFile?.delete()
    }

    companion object {
        private fun generated(path: Path): Boolean {
            val name = path.fileName.toString()
            return runCatching { UUID.fromString(name).toString() == name }.getOrDefault(false)
        }

        /** Only for app-owned staging. walkFileTree does not follow symbolic links. */
        fun removeTree(root: Path) {
            runCatching {
                Files.walkFileTree(root, object : SimpleFileVisitor<Path>() {
                    override fun visitFile(file: Path, attrs: BasicFileAttributes): FileVisitResult {
                        Files.deleteIfExists(file)
                        return FileVisitResult.CONTINUE
                    }
                    override fun postVisitDirectory(dir: Path, exc: java.io.IOException?): FileVisitResult {
                        Files.deleteIfExists(dir)
                        return FileVisitResult.CONTINUE
                    }
                })
            }
        }

        /** Cold-start only, before a native engine exists. Visit bounded UUID directories; never recurse or follow links. */
        fun clearAbandoned(root: File, maximumDirectories: Int = 256) {
            if (!root.isDirectory || Files.isSymbolicLink(root.toPath())) return
            val rootPath = root.canonicalFile.toPath()
            var visited = 0
            Files.newDirectoryStream(rootPath).use { entries ->
                for (directory in entries) {
                    if (!generated(directory) || !Files.isDirectory(directory, LinkOption.NOFOLLOW_LINKS)) continue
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
