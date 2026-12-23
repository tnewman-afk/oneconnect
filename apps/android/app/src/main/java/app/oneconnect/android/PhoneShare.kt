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
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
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
    private val audioChanged = Channel<Unit>(Channel.CONFLATED)
    private val volumes = object : android.content.BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: android.content.Intent?) { audioChanged.trySend(Unit) }
    }
    /** An [AudioManager.OnModeChangedListener], held loosely because Android 10 and 11 don't have it. */
    private var modes: Any? = null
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
        // Volume and call changes are pushed by Android; nothing wakes to look for them.
        runCatching { context.registerReceiver(volumes, android.content.IntentFilter("android.media.VOLUME_CHANGED_ACTION").apply { addAction("android.media.STREAM_MUTE_CHANGED_ACTION") }) }
        if (Build.VERSION.SDK_INT >= 31) runCatching {
            modes = AudioManager.OnModeChangedListener { audioChanged.trySend(Unit) }.also { audio.addOnModeChangedListener(context.mainExecutor, it) }
        }
        jobs += scope.launch { volumeAndCalls() }
        jobs += scope.launch { photos() }
        jobs += scope.launch {
            // Devices drop a player they haven't heard about for 10 seconds, so a
            // player is repeated, but only while a connected device may see it.
            whileAnyone { it.permissions.shareMedia }.collectLatest { wanted ->
                while (wanted) {
                    withContext(Dispatchers.Main) { PhoneListener.instance?.mediaStatus() }?.let { ConnectionRepository.updateLocalMedia(it) }
                    delay(5_000)
                }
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

    /** Whether a connected device passes [test], as it changes. */
    private fun whileAnyone(test: (Peer) -> Boolean) = ConnectionRepository.state
        .map { state -> state.snapshot.peers.any { it.paired && it.online && test(it) } }.distinctUntilChanged()

    fun close() {
        runCatching { context.unregisterReceiver(volumes) }
        if (Build.VERSION.SDK_INT >= 31) (modes as? AudioManager.OnModeChangedListener)?.let { runCatching { audio.removeOnModeChangedListener(it) } }
        modes = null
        if (observing) runCatching { context.contentResolver.unregisterContentObserver(observer) }
        observing = false
        jobs.forEach { it.cancel() }
        jobs.clear()
        photosChanged.close()
        audioChanged.close()
    }

    private suspend fun handle(message: ChannelMessage) {
        if (!message.granted) return
        val body = message.body as? JsonObject ?: JsonObject(emptyMap())
        if (message.channel == "input") {
            withContext(Dispatchers.Main) {
                if (!RemoteControl.allowed(context, message.peerId)) return@withContext
                when (message.key) {
                    "text" -> (body["text"] as? JsonPrimitive)?.contentOrNull?.let { text ->
                        KeyboardLoan.typing(context) { RemoteControl.allowed(context, message.peerId) && RemoteKeyboard.instance?.type(text) == true }
                    }
                    "key" -> (body["key"] as? JsonPrimitive)?.contentOrNull?.let {
                        if (RemoteKeyboard.instance?.key(it) != true) RemoteControl.instance?.key(it)
                    }
                    "move", "click", "scroll", "tap", "moveTo", "button" ->
                        RemoteControl.instance?.pointer(message.peerId, message.key, body)
                }
            }
            return
        }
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
        var lastVolume: Pair<Int, Boolean>? = null
        while (scope.isActive) {
            val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
            val volume = audio.getStreamVolume(AudioManager.STREAM_MUSIC) * 100 / max to audio.isStreamMute(AudioManager.STREAM_MUSIC)
            if (volume != lastVolume && ConnectionRepository.channelSet("volume", "output", buildJsonObject { put("level", volume.first); put("muted", volume.second) })) lastVolume = volume
            val call = when (audio.mode) {
                AudioManager.MODE_RINGTONE -> "ringing" // not interface text
                AudioManager.MODE_IN_CALL, AudioManager.MODE_IN_COMMUNICATION -> "call" // not interface text
                else -> "idle" // not interface text
            }
            // Only PCs that let this phone control their media, and that listen for calls.
            val listeners = ConnectionRepository.state.value.snapshot.peers.filter { it.online && it.paired && it.capabilities?.containsKey("calls") == true && it.allows("media") == true }
            if (call != lastCall) {
                lastCall = call
                if (call == "idle") Telephony.restoreRinger(context) // not interface text
                listeners.forEach { peer -> ConnectionRepository.channelSend(peer.id, "calls", "state", buildJsonObject { put("state", call) }) }
            }
            // Android 10 and 11 don't announce calls, so look for one only while a PC would pause for it.
            val look = if (Build.VERSION.SDK_INT < 31 && listeners.isNotEmpty()) 2_000L else 300_000L
            withTimeoutOrNull(look) { audioChanged.receive() }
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
        // Looks when the gallery changes or a device is newly allowed.
        ConnectionRepository.state.map { state ->
            val online = state.snapshot.peers.filter { it.paired && it.online }
            online.any { it.permissions.sharePhotos } to online.any { it.permissions.sendScreenshots }
        }.distinctUntilChanged().collectLatest { (recent, screenshots) ->
            while (recent || screenshots) {
                val peers = ConnectionRepository.state.value.snapshot.peers
                if (canReadPhotos()) {
                    val newest = if (recent) newest(RECENT) else emptyList()
                    for (photo in newest) if (photo.id !in shared) {
                        val thumb = thumbnail(photo.id) ?: continue
                        if (ConnectionRepository.channelSet("photos", "recent:${photo.id}", buildJsonObject {
                                put("id", photo.id); put("name", photo.name.take(120)); put("size", photo.size); put("taken", photo.taken); put("thumb", thumb)
                            })) shared += photo.id
                    }
                    (shared - newest.map { it.id }.toSet()).forEach { stale ->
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
                // Android doesn't say when photo access is granted, so check for that until it is.
                if (canReadPhotos()) photosChanged.receive() else withTimeoutOrNull(15_000) { photosChanged.receive() }
                // A new photo is announced several times while the camera finishes writing it.
                delay(1_500)
            }
        }
    }

    companion object { private const val RECENT = 12 }
}
