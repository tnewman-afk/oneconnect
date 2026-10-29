package app.oneconnect.android

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import java.io.File
import java.util.UUID

/**
 * Copies for sends the engine reads from disk but Android only offers as
 * content: a whole folder picked with the folder picker (sent with its
 * structure, 4.2) and a single file sent as a guest (4.10). They live under
 * the cache's `outgoing-extra` and are removed when connections stop or the
 * app next starts.
 */
internal object OutgoingTrees {
    private const val DIR = "outgoing-extra" // not interface text
    private const val MAX_FILES = 10_000
    private const val MAX_DEPTH = 16

    private fun root(context: Context) = File(context.cacheDir, DIR)

    @Volatile private var known: File? = null

    /** Removes every copy; called when connections start, which also remembers where they live. */
    fun clear(context: Context) { known = root(context); clearKnown() }

    /** Removes every copy once the engine has stopped reading them. */
    fun clearKnown() { known?.let { runCatching { it.deleteRecursively() } } }

    private fun fresh(context: Context) = File(root(context), UUID.randomUUID().toString()).apply { mkdirs() }

    /** A safe single path segment, as the engine's own name rule wants. */
    fun safe(name: String): String = name.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001f]"), "_").trim().trimEnd('.').take(200).ifBlank { "file" } // not interface text

    /** Copies a picked folder with its structure; returns the copy's path. */
    fun stageFolder(context: Context, tree: Uri): File {
        val treeId = DocumentsContract.getTreeDocumentId(tree)
        val name = context.contentResolver.query(DocumentsContract.buildDocumentUriUsingTree(tree, treeId), arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "Folder" // not interface text
        val top = File(fresh(context), safe(name)).apply { mkdirs() }
        var count = 0
        fun copy(parent: String, into: File, depth: Int) {
            check(depth <= MAX_DEPTH) { "Folder is nested too deeply" } // not interface text: engine-level limit
            val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
            val columns = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_MIME_TYPE)
            context.contentResolver.query(children, columns, null, null, null)?.use { c ->
                while (c.moveToNext()) {
                    val id = c.getString(0); val child = safe(c.getString(1).orEmpty())
                    if (child.startsWith('.')) continue
                    if (c.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) copy(id, File(into, child).apply { mkdirs() }, depth + 1)
                    else {
                        check(++count <= MAX_FILES) { "Folder has too many files" } // not interface text: engine-level limit
                        context.contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, id))?.use { input ->
                            File(into, child).outputStream().use { input.copyTo(it, 64 * 1024) }
                        }
                    }
                }
            }
        }
        copy(treeId, top, 1)
        return top
    }

    /** Copies one picked file; returns the copy's path. */
    fun stageFile(context: Context, uri: Uri): File {
        val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file" // not interface text
        val file = File(fresh(context), safe(name))
        context.contentResolver.openInputStream(uri)?.use { input -> file.outputStream().use { input.copyTo(it, 64 * 1024) } } ?: error("Couldn't read that file") // not interface text
        return file
    }
}
