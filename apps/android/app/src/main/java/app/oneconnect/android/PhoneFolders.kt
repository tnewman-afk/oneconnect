package app.oneconnect.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

/**
 * Folders shared from this phone (4.13), mirroring a PC's Shared folders: the
 * person picks folders with Android's folder picker, and devices allowed to
 * browse this phone's files (the `library` grant) list them and download
 * files. A listing is shared as channel state under the asker's request id,
 * so a PC's window can read it from its snapshot; the newest few are kept.
 */
internal object PhoneFolders {
    private const val PREF = "shared_folders" // not interface text
    private const val KEEP_LISTINGS = 4
    private const val MAX_ENTRIES = 300
    private val listings = ArrayDeque<String>()

    fun folders(context: Context): List<Uri> = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)
        .getString(PREF, null).orEmpty().lines().filter { it.isNotBlank() }.map(Uri::parse)

    private fun save(context: Context, folders: List<Uri>) {
        context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putString(PREF, folders.joinToString("\n")).apply()
        ConnectionRepository.launch { publish(context) }
    }

    fun add(context: Context, tree: Uri) {
        runCatching { context.contentResolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        if (tree !in folders(context)) save(context, folders(context) + tree)
    }

    fun remove(context: Context, tree: Uri) {
        runCatching { context.contentResolver.releasePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        save(context, folders(context) - tree)
    }

    fun name(context: Context, tree: Uri): String = runCatching {
        val doc = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        context.contentResolver.query(doc, arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
    }.getOrNull() ?: tree.lastPathSegment.orEmpty().substringAfterLast(':').ifBlank { tree.toString() }

    /** The shared folders' names, for devices allowed to browse. */
    suspend fun publish(context: Context) {
        ConnectionRepository.channelSet("folders", "roots", buildJsonObject {
            putJsonArray("items") { folders(context).forEachIndexed { i, tree -> addJsonObject { put("id", "p$i"); put("name", name(context, tree).take(120)) } } }
        })
    }

    private data class Entry(val id: String, val name: String, val dir: Boolean, val size: Long)

    private fun children(context: Context, tree: Uri, parent: String): List<Entry> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
        val columns = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_MIME_TYPE, DocumentsContract.Document.COLUMN_SIZE)
        return context.contentResolver.query(uri, columns, null, null, null)?.use { c ->
            buildList { while (c.moveToNext()) add(Entry(c.getString(0), c.getString(1).orEmpty(), c.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR, if (c.isNull(3)) 0 else c.getLong(3))) }
        }.orEmpty()
    }

    /** Walks a relative path inside a shared folder by name; nothing outside it can be named. */
    private fun resolve(context: Context, root: String, path: String): Pair<Uri, Entry>? {
        val tree = root.removePrefix("p").toIntOrNull()?.let { folders(context).getOrNull(it) } ?: return null
        val segments = path.split('/').filter { it.isNotEmpty() }
        if (segments.any { it == ".." || it == "." }) return null
        var current = Entry(DocumentsContract.getTreeDocumentId(tree), "", true, 0)
        for (segment in segments) current = children(context, tree, current.id).find { it.name == segment } ?: return null
        return tree to current
    }

    suspend fun list(context: Context, body: JsonObject) {
        val field = { name: String -> (body[name] as? JsonPrimitive)?.contentOrNull.orEmpty() }
        val request = field("request").takeIf { it.isNotBlank() && it.length <= 64 } ?: return
        val root = field("root"); val path = field("path")
        val found = runCatching { resolve(context, root, path) }.getOrNull()
        val entries = found?.takeIf { it.second.dir }?.let { (tree, dir) ->
            runCatching { children(context, tree, dir.id) }.getOrNull()
        }?.filter { !it.name.startsWith('.') }?.sortedWith(compareBy<Entry> { !it.dir }.thenBy { it.name.lowercase() })?.take(MAX_ENTRIES)
        val key = "listing:$request"
        ConnectionRepository.channelSet("folders", key, buildJsonObject {
            put("request", request); put("root", root); put("path", path)
            putJsonArray("entries") { entries.orEmpty().forEach { e -> addJsonObject { put("name", e.name.take(200)); put("dir", e.dir); put("size", if (e.dir) 0 else e.size) } } }
            if (entries == null) put("error", context.getString(R.string.phone_folders_missing))
        })
        listings.addLast(key)
        while (listings.size > KEEP_LISTINGS) ConnectionRepository.channelSet("folders", listings.removeFirst(), null)
    }

    suspend fun get(context: Context, peerId: String, body: JsonObject) {
        val field = { name: String -> (body[name] as? JsonPrimitive)?.contentOrNull.orEmpty() }
        val (tree, file) = runCatching { resolve(context, field("root"), field("path")) }.getOrNull() ?: return
        if (file.dir) return
        ConnectionRepository.sendFile(context, peerId, DocumentsContract.buildDocumentUriUsingTree(tree, file.id))
    }
}
