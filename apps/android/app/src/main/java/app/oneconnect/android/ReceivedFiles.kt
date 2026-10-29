package app.oneconnect.android

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import java.io.File

/**
 * Received files land in Downloads/OneConnect through MediaStore (no storage
 * permission), so any app can open them. "Keep received files private"
 * leaves them in app storage until the person saves or shares one.
 */
object ReceivedFiles {
    private const val PREFS = "received_files"
    private const val KEEP_PRIVATE = "keep_private"
    private const val FOLDER = "Download/OneConnect"

    fun keepPrivate(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getBoolean(KEEP_PRIVATE, false)
    fun setKeepPrivate(context: Context, value: Boolean) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putBoolean(KEEP_PRIVATE, value).apply()

    /** The Downloads copy of a transfer, if one was saved. */
    fun savedUri(context: Context, transferId: String): Uri? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(transferId, null)?.let(Uri::parse)

    fun mimeType(name: String): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"

    /** The engine's verified copy, resolved inside the receive folder only (a folder's files sit in its subfolders). */
    fun privateFile(snapshot: Snapshot, transfer: Transfer): File {
        val directory = File(snapshot.receiveDirectory).canonicalFile
        return File(directory, transfer.fileName).canonicalFile.also {
            ensure(it.toPath().startsWith(directory.toPath()) && it != directory && it.isFile, R.string.phone_file_gone)
        }
    }

    /** Where a file goes in Downloads: a folder's file keeps its folders under OneConnect. */
    fun downloadsPath(fileName: String): String =
        (listOf(FOLDER) + fileName.split('/').dropLast(1).map(::safeFileName)).joinToString("/")

    /** Copy a finished file to Downloads/OneConnect and remember where it went. */
    fun saveToDownloads(context: Context, snapshot: Snapshot, transfer: Transfer): Uri? = runCatching {
        savedUri(context, transfer.id)?.let { return it }
        val source = privateFile(snapshot, transfer)
        val resolver = context.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, safeFileName(transfer.fileName))
            put(MediaStore.Downloads.MIME_TYPE, mimeType(transfer.fileName))
            put(MediaStore.Downloads.RELATIVE_PATH, downloadsPath(transfer.fileName))
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return null
        try {
            source.inputStream().use { input -> resolver.openOutputStream(uri, "w")?.use { input.copyTo(it, 64 * 1024) } ?: throw UiTextException(uiText(R.string.phone_downloads_unavailable)) }
            resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
        } catch (error: Exception) {
            resolver.delete(uri, null, null)
            throw error
        }
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(transfer.id, uri.toString()).apply()
        // The Downloads copy is the one people use; the private copy is no longer needed.
        source.delete()
        uri
    }.getOrNull()

    private fun contentUri(context: Context, snapshot: Snapshot, transfer: Transfer): Uri =
        savedUri(context, transfer.id) ?: FileProvider.getUriForFile(context, "${context.packageName}.files", privateFile(snapshot, transfer))

    fun openIntent(context: Context, snapshot: Snapshot, transfer: Transfer): Intent =
        Intent(Intent.ACTION_VIEW).setDataAndType(contentUri(context, snapshot, transfer), mimeType(transfer.fileName))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)

    fun shareIntent(context: Context, snapshot: Snapshot, transfer: Transfer, title: String): Intent {
        val uri = contentUri(context, snapshot, transfer)
        return Intent.createChooser(Intent(Intent.ACTION_SEND).setType(mimeType(transfer.fileName)).putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), title).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
