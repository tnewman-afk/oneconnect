package app.oneconnect.android

import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.View
import java.lang.ref.WeakReference

/**
 * Haptic feedback through the system's own constants, so it follows the
 * person's touch-feedback setting and needs no vibrate permission. The
 * screen's view is remembered while the app is shown; nothing plays when
 * it isn't (from a notification action, say).
 */
internal object Haptics {
    enum class Kind { TAP, CONFIRM, REJECT, TOGGLE_ON, TOGGLE_OFF, TICK }

    @Volatile private var host: WeakReference<View>? = null
    private var pending: Runnable? = null

    fun attach(view: View) { host = WeakReference(view) }
    fun detach(view: View) {
        if (host?.get() !== view) return
        pending?.let(view::removeCallbacks)
        pending = null
        host = null
    }

    /** Plays on the next frame; a tap followed at once by its command's confirm plays only the confirm. */
    fun play(kind: Kind) {
        val view = host?.get() ?: return
        view.post {
            if (host?.get() !== view) return@post
            pending?.let(view::removeCallbacks)
            val next = Runnable {
                if (host?.get() === view) {
                    pending = null
                    view.performHapticFeedback(constant(kind, Build.VERSION.SDK_INT))
                }
            }
            pending = next
            view.post(next)
        }
    }

    /** The system constant for a kind, with older equivalents below the API that added it. */
    fun constant(kind: Kind, sdk: Int): Int = when (kind) {
        Kind.TAP -> HapticFeedbackConstants.VIRTUAL_KEY
        Kind.TICK -> HapticFeedbackConstants.CLOCK_TICK
        Kind.CONFIRM -> if (sdk >= 30) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.VIRTUAL_KEY
        Kind.REJECT -> if (sdk >= 30) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS
        Kind.TOGGLE_ON -> if (sdk >= 34) HapticFeedbackConstants.TOGGLE_ON else HapticFeedbackConstants.VIRTUAL_KEY
        Kind.TOGGLE_OFF -> if (sdk >= 34) HapticFeedbackConstants.TOGGLE_OFF else HapticFeedbackConstants.VIRTUAL_KEY
    }

    fun toggle(on: Boolean) = play(if (on) Kind.TOGGLE_ON else Kind.TOGGLE_OFF)

    /**
     * What an engine command feels like: a firm confirm when something is
     * accepted, sent or downloaded, a reject when something is declined or
     * removed, a light tap otherwise. Permission switches play their own toggle.
     */
    fun forCommand(action: String, fields: List<Pair<String, String>>): Kind? {
        val value = { key: String -> fields.firstOrNull { it.first == key }?.second }
        return when (action) {
            "setPermission" -> null
            "approvePairing", "downloadSharedFile", "sendText", "openOnDevice", "connect", "createGroup", "addToMyDevices", "createInvitation" -> Kind.CONFIRM
            "answerFileOffer" -> if (value("accept") == "true") Kind.CONFIRM else Kind.REJECT
            "rejectPairing", "unpair", "deleteGroup", "cancelTransfer", "clearHistory", "revokeInvitation", "dismissGrantRequest" -> Kind.REJECT
            "requestAction" -> if (value("active") == "false") Kind.TAP else Kind.CONFIRM
            "mediaCommand" -> Kind.TICK
            else -> Kind.TAP
        }
    }
}
