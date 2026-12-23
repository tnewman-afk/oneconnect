package app.oneconnect.android

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import java.io.File
import java.io.InputStream
import java.util.UUID
import kotlinx.coroutines.ensureActive
import kotlin.coroutines.coroutineContext

/**
 * Copies for sends the engine reads from disk but Android only offers as
 * content: a whole folder picked with the folder picker (sent with its
 * structure, 4.2) and a single file sent as a guest (4.10).
 */
internal object OutgoingTrees {
    private const val MAX_FILES = 10_000
    private const val MAX_DEPTH = 16
    private const val GIB = 1024L * 1024 * 1024
    private const val RESERVE = 32L * 1024 * 1024

    fun durableRoot(context: Context) = File(context.noBackupFilesDir, "pending-sends")

    private suspend fun stage(root: File, name: String, copy: suspend (File) -> Unit): File {
        val directory = File(root, UUID.randomUUID().toString())
        ensure(directory.mkdirs(), R.string.phone_no_space_to_prepare)
        val target = File(directory, safe(name))
        try {
            copy(target)
            return target
        } catch (error: Throwable) {
            OutgoingFileStore.removeTree(directory.toPath())
            throw error
        }
    }

    /** Providers need not report sizes. Enforce limits while reading and
     * never replace a sibling with the same sanitised name. */
    internal suspend fun copyFile(input: InputStream, target: File, budget: Long): Long {
        ensure(target.createNewFile(), R.string.phone_duplicate_folder_name)
        var written = 0L
        target.outputStream().use { output ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
                coroutineContext.ensureActive()
                val bytes = input.read(buffer)
                if (bytes < 0) break
                written += bytes
                ensure(written <= 10 * GIB, R.string.phone_file_too_large)
                ensure(written <= budget, R.string.phone_file_exceeds_storage)
                output.write(buffer, 0, bytes)
            }
        }
        return written
    }

    /** A safe single path segment, as the engine's own name rule wants. */
    fun safe(name: String): String = name.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001f]"), "_").trim().trimEnd('.').take(200).ifBlank { "file" } // not interface text

    /** Copies a picked folder with its structure; returns the copy's path. */
    suspend fun stageFolder(context: Context, tree: Uri): File {
        val treeId = DocumentsContract.getTreeDocumentId(tree)
        val name = context.contentResolver.query(DocumentsContract.buildDocumentUriUsingTree(tree, treeId), arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "Folder" // not interface text
        var count = 0
        var remaining = 64 * GIB
        suspend fun copy(parent: String, into: File, depth: Int) {
            ensure(depth <= MAX_DEPTH, R.string.phone_folder_too_deep)
            ensure(into.mkdir(), R.string.phone_duplicate_folder_name)
            val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
            val columns = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_MIME_TYPE)
            context.contentResolver.query(children, columns, null, null, null)?.use { c ->
                while (c.moveToNext()) {
                    coroutineContext.ensureActive()
                    val id = c.getString(0); val child = safe(c.getString(1).orEmpty())
                    if (child.startsWith('.')) continue
                    if (c.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) copy(id, File(into, child), depth + 1)
                    else {
                        ensure(++count <= MAX_FILES, R.string.phone_folder_too_many)
                        context.contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, id))?.use { input ->
                            remaining -= copyFile(input, File(into, child), minOf(remaining, into.usableSpace - RESERVE))
                        } ?: throw UiTextException(uiText(R.string.phone_file_unreadable))
                    }
                }
            } ?: throw UiTextException(uiText(R.string.phone_folder_unreadable))
        }
        return stage(durableRoot(context), name) { top -> copy(treeId, top, 1) }
    }

    /** Copies one picked file; returns the copy's path. */
    suspend fun stageFile(context: Context, uri: Uri): File {
        val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file" // not interface text
        return stage(File(context.cacheDir, "outgoing"), name) { file ->
            context.contentResolver.openInputStream(uri)?.use { input ->
                copyFile(input, file, file.parentFile!!.usableSpace - RESERVE)
            } ?: throw UiTextException(uiText(R.string.phone_file_unreadable))
        }
    }
}
