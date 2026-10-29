package app.oneconnect.android

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.graphics.Bitmap
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Base64
import android.util.Size
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.*
import java.io.ByteArrayOutputStream

/**
 * What this phone shares over channels while connections run: its volume,
 * whether it has a call (so allowed PCs pause their media), recent photos and
 * new screenshots, and what's playing. Requests from other devices are acted
 * on only when this phone allowed the sender ([ChannelMessage.granted]).
 */
internal class PhoneShare(private val context: Context, private val scope: CoroutineScope) {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val photosChanged = Channel<Unit>(Channel.CONFLATED)
    private val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) { photosChanged.trySend(Unit) }
    }
    private val jobs = mutableListOf<Job>()
    private var observing = false

    fun start() {
        observing = runCatching { context.contentResolver.registerContentObserver(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true, observer) }.isSuccess
        jobs += scope.launch { ConnectionRepository.channelMessages.collect(::handle) }
        jobs += scope.launch {
            ConnectionRepository.mediaCommands.collect { command ->
                val error = withContext(Dispatchers.Main) { PhoneListener.instance?.control(command) ?: "Nothing is playing" } // not interface text: engine-level reply
                ConnectionRepository.finishMediaCommand(command, error)
            }
        }
        jobs += scope.launch { volumeAndCalls() }
        jobs += scope.launch { photos() }
        jobs += scope.launch {
            // Devices drop a player they haven't heard about for 10 seconds.
            while (isActive) {
                withContext(Dispatchers.Main) { PhoneListener.instance?.mediaStatus() }.let { ConnectionRepository.updateLocalMedia(it) }
                delay(5_000)
            }
        }
        PhoneListener.instance?.shareAll()
        jobs += scope.launch { PhoneFolders.publish(context) }
        // A PC sharing its mouse here keeps its cursor on this screen's shape.
        jobs += scope.launch {
            val size = context.resources.displayMetrics
            ConnectionRepository.channelSet("pen", "screen", buildJsonObject { put("w", size.widthPixels); put("h", size.heightPixels) })
        }
    }

    fun close() {
        if (observing) runCatching { context.contentResolver.unregisterContentObserver(observer) }
        observing = false
        jobs.forEach { it.cancel() }
        jobs.clear()
        photosChanged.close()
    }

    private suspend fun handle(message: ChannelMessage) {
        if (!message.granted) return
        val body = message.body as? JsonObject ?: JsonObject(emptyMap())
        when (message.channel to message.key) {
            "volume" to "set" -> {
                val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
                (body["level"] as? JsonPrimitive)?.intOrNull?.let { audio.setStreamVolume(AudioManager.STREAM_MUSIC, (it.coerceIn(0, 100) * max + 50) / 100, 0) }
                (body["muted"] as? JsonPrimitive)?.booleanOrNull?.let { audio.adjustStreamVolume(AudioManager.STREAM_MUSIC, if (it) AudioManager.ADJUST_MUTE else AudioManager.ADJUST_UNMUTE, 0) }
            }
            "notifications" to "reply", "notifications" to "action", "notifications" to "dismiss" -> {
                val key = (body["key"] as? JsonPrimitive)?.contentOrNull ?: return
                withContext(Dispatchers.Main) { PhoneListener.instance?.act(key, message.key, body) }
            }
            // A device seeing this phone's calls may quiet one that is ringing.
            "notifications" to "silence" -> withContext(Dispatchers.Main) { Telephony.silence(context) }
            // A device seeing this phone's notifications may ask to stop seeing one app's.
            "notifications" to "mute" -> {
                val app = (body["app"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.length <= 200 } ?: return
                withContext(Dispatchers.Main) { PhoneListener.setMuted(context, app, true) }
            }
            "clipboard" to "image" -> {
                val name = (body["name"] as? JsonPrimitive)?.contentOrNull ?: return
                withContext(Dispatchers.Main) { ClipboardSync.expectImage(message.peerId, name) }
            }
            // A PC allowed to type here: the OneConnect keyboard puts it in the focused field;
            // otherwise remote control (if turned on) adds it to the field or acts on the key.
            "input" to "text" -> {
                val text = (body["text"] as? JsonPrimitive)?.contentOrNull ?: return
                withContext(Dispatchers.Main) { if (RemoteKeyboard.instance?.type(text) != true) RemoteControl.instance?.type(text) }
            }
            "input" to "key" -> {
                val key = (body["key"] as? JsonPrimitive)?.contentOrNull ?: return
                withContext(Dispatchers.Main) { if (RemoteKeyboard.instance?.key(key) != true) RemoteControl.instance?.key(key) }
            }
            "input" to "move", "input" to "click", "input" to "scroll", "input" to "tap", "input" to "moveTo", "input" to "button" ->
                withContext(Dispatchers.Main) { RemoteControl.instance?.pointer(message.key, body) }
            // Folders shared from this phone, for devices allowed to browse its files.
            "folders" to "list" -> PhoneFolders.list(context, body)
            "folders" to "get" -> PhoneFolders.get(context, message.peerId, body)
            "photos" to "get" -> {
                val id = (body["id"] as? JsonPrimitive)?.longOrNull ?: return
                ConnectionRepository.sendFile(context, message.peerId, ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id))
            }
        }
    }

    /** Volume as a percentage, and the call state for PCs that pause media while this phone has a call. */
    private suspend fun volumeAndCalls() {
        var lastCall = "idle" // not interface text
        while (scope.isActive) {
            val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
            ConnectionRepository.channelSet("volume", "output", buildJsonObject {
                put("level", audio.getStreamVolume(AudioManager.STREAM_MUSIC) * 100 / max)
                put("muted", audio.isStreamMute(AudioManager.STREAM_MUSIC))
            })
            val call = when (audio.mode) {
                AudioManager.MODE_RINGTONE -> "ringing" // not interface text
                AudioManager.MODE_IN_CALL, AudioManager.MODE_IN_COMMUNICATION -> "call" // not interface text
                else -> "idle" // not interface text
            }
            if (call != lastCall) {
                lastCall = call
                if (call == "idle") Telephony.restoreRinger(context) // not interface text
                // Only PCs that let this phone control their media, and that listen for calls.
                ConnectionRepository.state.value.snapshot.peers.filter { it.online && it.paired && it.capabilities?.containsKey("calls") == true && it.allows("media") == true }.forEach { peer ->
                    ConnectionRepository.channelSend(peer.id, "calls", "state", buildJsonObject { put("state", call) })
                }
            }
            delay(1_000)
        }
    }

    private fun canReadPhotos() = context.checkSelfPermission(
        if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE,
    ) == PackageManager.PERMISSION_GRANTED

    private data class Photo(val id: Long, val name: String, val size: Long, val taken: Long, val path: String)

    private fun newest(limit: Int): List<Photo> {
        val projection = arrayOf(MediaStore.Images.Media._ID, MediaStore.Images.Media.DISPLAY_NAME, MediaStore.Images.Media.SIZE, MediaStore.Images.Media.DATE_ADDED, MediaStore.Images.Media.RELATIVE_PATH)
        return runCatching {
            context.contentResolver.query(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, projection, null, null, "${MediaStore.Images.Media.DATE_ADDED} DESC")?.use { cursor ->
                buildList {
                    while (size < limit && cursor.moveToNext()) add(Photo(cursor.getLong(0), cursor.getString(1).orEmpty(), cursor.getLong(2), cursor.getLong(3), cursor.getString(4).orEmpty()))
                }
            }
        }.getOrNull().orEmpty()
    }

    private fun thumbnail(id: Long): String? = runCatching {
        val uri: Uri = ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id)
        val bitmap = context.contentResolver.loadThumbnail(uri, Size(192, 192), null)
        val bytes = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, 60, it) }.toByteArray()
        bytes.takeIf { it.size <= 30_000 }?.let { Base64.encodeToString(it, Base64.NO_WRAP) }
    }.getOrNull()

    /** The newest photos for devices allowed to see them, and new screenshots to devices set to get them. */
    private suspend fun photos() {
        val shared = mutableSetOf<Long>()
        var newestSeen = System.currentTimeMillis() / 1000
        while (scope.isActive) {
            val peers = ConnectionRepository.state.value.snapshot.peers
            if (canReadPhotos()) {
                val recent = if (peers.any { it.permissions.sharePhotos }) newest(RECENT) else emptyList()
                for (photo in recent) if (photo.id !in shared) {
                    val thumb = thumbnail(photo.id) ?: continue
                    if (ConnectionRepository.channelSet("photos", "recent:${photo.id}", buildJsonObject {
                            put("id", photo.id); put("name", photo.name.take(120)); put("size", photo.size); put("taken", photo.taken); put("thumb", thumb)
                        })) shared += photo.id
                }
                (shared - recent.map { it.id }.toSet()).forEach { stale ->
                    if (ConnectionRepository.channelSet("photos", "recent:$stale", null)) shared -= stale
                }
                // Screenshots taken since the last look, once each.
                val fresh = newest(4).filter { it.taken > newestSeen }
                fresh.maxOfOrNull { it.taken }?.let { newestSeen = it }
                fresh.filter { it.path.contains("Screenshots", ignoreCase = true) }.forEach { shot ->
                    peers.filter { it.online && it.paired && it.permissions.sendScreenshots }.forEach { peer ->
                        ConnectionRepository.sendFile(context, peer.id, ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, shot.id))
                    }
                }
            }
            withTimeoutOrNull(30_000) { photosChanged.receive() }
            delay(1_500)
        }
    }

    companion object { private const val RECENT = 12 }
}
