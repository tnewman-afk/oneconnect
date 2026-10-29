package app.oneconnect.android

import android.Manifest
import android.app.Notification
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioManager
import android.net.Uri
import android.provider.ContactsContract
import androidx.core.app.NotificationCompat
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

/**
 * Calls and messages, the Play-safe way (plan decision A): everything comes
 * from the notifications this phone already shares, so no SMS or call-log
 * permission is needed. Contact names are optional (READ_CONTACTS) and only
 * replace a bare number shown in a call or message.
 */
internal object Telephony {
    /** The notification categories that become calls and conversations on a PC. */
    fun kindOf(category: String?, messagingStyle: Boolean): String? = when {
        category == Notification.CATEGORY_CALL -> "call" // not interface text
        category == MISSED_CALL -> "missedCall" // not interface text
        category == Notification.CATEGORY_MESSAGE || messagingStyle -> "message" // not interface text
        else -> null
    }

    /** Ongoing notifications are normally skipped; a call's is the one worth showing. */
    fun shownWhileOngoing(category: String?) = category == Notification.CATEGORY_CALL

    /** "incoming" while it rings, "ongoing" once answered, from a CallStyle notification or the audio mode. */
    fun callType(extraCallType: Int, ringing: Boolean): String = when (extraCallType) {
        CALL_INCOMING, CALL_SCREENING -> "incoming" // not interface text
        CALL_ONGOING -> "ongoing" // not interface text
        else -> if (ringing) "incoming" else "ongoing" // not interface text
    }

    /** A title that is only a phone number, the case where a contact name helps. */
    fun looksLikeNumber(text: String): Boolean {
        val digits = text.count(Char::isDigit)
        return digits >= 3 && text.all { it.isDigit() || it in " +-().#*" }
    }

    fun canReadContacts(context: Context) = context.checkSelfPermission(Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED

    /** The saved name for a number, when the person let OneConnect read contacts. */
    fun contactName(context: Context, text: String): String? {
        if (!looksLikeNumber(text) || !canReadContacts(context)) return null
        val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(text.trim()))
        return runCatching {
            context.contentResolver.query(uri, arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }
        }.getOrNull()?.takeIf { it.isNotBlank() }
    }

    /** Adds the call or conversation fields to a shared notification's body. */
    fun describe(context: Context, notification: Notification, title: String, builder: JsonObjectBuilder): String? {
        val style = runCatching { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(notification) }.getOrNull()
        val kind = kindOf(notification.category, style != null) ?: return null
        builder.put("kind", kind)
        contactName(context, title)?.let { builder.put("person", it.take(200)) }
        when (kind) {
            "call" -> {
                val ringing = context.getSystemService(AudioManager::class.java)?.mode == AudioManager.MODE_RINGTONE
                builder.put("callType", callType(notification.extras.getInt(EXTRA_CALL_TYPE, 0), ringing))
            }
            "message" -> if (style != null) {
                style.conversationTitle?.toString()?.takeIf { it.isNotBlank() }?.let { builder.put("conversation", it.take(200)) }
                builder.put("group", style.isGroupConversation)
                builder.putJsonArray("messages") {
                    style.messages.takeLast(MAX_MESSAGES).forEach { message ->
                        val from = message.person?.name?.toString()?.let { contactName(context, it) ?: it }
                        addJsonObject {
                            put("from", from?.take(120))
                            put("text", message.text?.toString().orEmpty().take(1000))
                            put("time", message.timestamp / 1000)
                            // Pictures stay on the phone for now; the PC says one was sent.
                            if (message.dataMimeType?.startsWith("image/") == true) put("image", true)
                        }
                    }
                }
            }
        }
        return kind
    }

    private var ringerBefore: Int? = null

    /** Quiets a ringing call without needing Do Not Disturb access: vibrate, put back when the call ends. */
    fun silence(context: Context) {
        val audio = context.getSystemService(AudioManager::class.java) ?: return
        if (audio.mode != AudioManager.MODE_RINGTONE || audio.ringerMode != AudioManager.RINGER_MODE_NORMAL) return
        runCatching { audio.ringerMode = AudioManager.RINGER_MODE_VIBRATE }.onSuccess { ringerBefore = AudioManager.RINGER_MODE_NORMAL }
    }

    fun restoreRinger(context: Context) {
        val before = ringerBefore ?: return
        ringerBefore = null
        val audio = context.getSystemService(AudioManager::class.java) ?: return
        // Only if nothing else changed it meanwhile.
        if (audio.ringerMode == AudioManager.RINGER_MODE_VIBRATE) runCatching { audio.ringerMode = before }
    }

    private const val MISSED_CALL = "missed_call" // not interface text: Notification.CATEGORY_MISSED_CALL (API 30)
    private const val EXTRA_CALL_TYPE = "android.callType" // not interface text: Notification.EXTRA_CALL_TYPE (API 31)
    private const val CALL_INCOMING = 1
    private const val CALL_ONGOING = 2
    private const val CALL_SCREENING = 3
    private const val MAX_MESSAGES = 8
}
