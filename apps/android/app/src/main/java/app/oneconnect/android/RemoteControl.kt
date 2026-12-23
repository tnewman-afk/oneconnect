package app.oneconnect.android

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.media.AudioManager
import android.os.Build
import android.app.KeyguardManager
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.put

/**
 * Remote control (plan §14, Phase 4, 4.5, decision B) and the tablet as a
 * shared-mouse receiver (4.7). An accessibility service, off until the person
 * turns it on after a prominent disclosure, and used by nothing else: it
 * carries out `input` messages from PCs this phone lets type here — system
 * navigation (Back, Home, Recents), moving focus with the arrows, media and
 * volume keys, and a pointer shown as a small cursor that taps, long-presses
 * and scrolls. Only allowed devices reach it (PhoneShare checks the grant).
 */
class RemoteControl : AccessibilityService() {
    companion object {
        @Volatile private var current: java.lang.ref.WeakReference<RemoteControl>? = null
        val instance: RemoteControl? get() = current?.get()

        /** Keys only a phone or TV understands, beyond the shared keyboard keys. */
        val REMOTE_KEYS = setOf("back", "homeScreen", "recents", "notifications", "playPause", "nextTrack", "previousTrack", "volumeUp", "volumeDown", "volumeMute")

        fun enabled(context: Context): Boolean = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
            .orEmpty().split(':').any { it.startsWith(context.packageName + "/") && it.endsWith(RemoteControl::class.java.simpleName) }

        /** A pointer step from a PC, limited so one message can't fling the cursor off screen. */
        fun step(value: Double?): Float = (value?.takeIf { it.isFinite() } ?: 0.0).coerceIn(-2000.0, 2000.0).toFloat()

        /** Re-check the live grant at execution, including delayed gestures. */
        internal fun allowed(state: AppState, peerId: String, interactive: Boolean, locked: Boolean): Boolean =
            interactive && !locked && state.running && state.snapshot.peers.any {
                it.id == peerId && it.paired && it.online && it.permissions.remoteInput
            }

        internal fun allowed(context: Context, peerId: String): Boolean =
            allowed(ConnectionRepository.state.value, peerId,
                context.getSystemService(PowerManager::class.java).isInteractive,
                context.getSystemService(KeyguardManager::class.java).isKeyguardLocked)
    }

    private var cursor: Cursor? = null
    private var x = 0f
    private var y = 0f
    private var lastMove = 0L
    /** Where and when a shared mouse's button went down, to tap or drag on release. */
    private var pressed: Triple<Float, Float, Long>? = null
    private var pointerOwner: String? = null

    override fun onServiceConnected() {
        current = java.lang.ref.WeakReference(this)
        val size = resources.displayMetrics
        x = size.widthPixels / 2f; y = size.heightPixels / 2f
        publish(true)
    }

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        if (instance === this) current = null
        hideCursor()
        publish(false)
        return super.onUnbind(intent)
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}
    override fun onInterrupt() = hideCursor()

    /** A named key; returns whether it did something. Called on the main thread. */
    fun key(name: String): Boolean {
        val global = when (name) {
            "back", "escape" -> GLOBAL_ACTION_BACK
            "homeScreen" -> GLOBAL_ACTION_HOME
            "recents" -> GLOBAL_ACTION_RECENTS
            "notifications" -> GLOBAL_ACTION_NOTIFICATIONS
            else -> null
        }
        if (global != null) return performGlobalAction(global)
        media(name)?.let { code ->
            val audio = getSystemService(AudioManager::class.java)
            audio.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code))
            audio.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, code))
            return true
        }
        volume(name)?.let { direction ->
            getSystemService(AudioManager::class.java).adjustStreamVolume(AudioManager.STREAM_MUSIC, direction, AudioManager.FLAG_SHOW_UI)
            return true
        }
        return when (name) {
            "up", "down", "left", "right" -> move(name)
            "enter", "space" -> if (Build.VERSION.SDK_INT >= 33) performGlobalAction(GLOBAL_ACTION_DPAD_CENTER) else focused()?.performAction(AccessibilityNodeInfo.ACTION_CLICK) == true
            else -> false
        }
    }

    private fun media(name: String) = when (name) {
        "playPause" -> KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE
        "nextTrack" -> KeyEvent.KEYCODE_MEDIA_NEXT
        "previousTrack" -> KeyEvent.KEYCODE_MEDIA_PREVIOUS
        else -> null
    }

    private fun volume(name: String) = when (name) {
        "volumeUp" -> AudioManager.ADJUST_RAISE
        "volumeDown" -> AudioManager.ADJUST_LOWER
        "volumeMute" -> AudioManager.ADJUST_TOGGLE_MUTE
        else -> null
    }

    /** Arrows move focus the way a TV remote's D-pad does. */
    private fun move(direction: String): Boolean {
        if (Build.VERSION.SDK_INT >= 33) {
            return performGlobalAction(when (direction) { "up" -> GLOBAL_ACTION_DPAD_UP; "down" -> GLOBAL_ACTION_DPAD_DOWN; "left" -> GLOBAL_ACTION_DPAD_LEFT; else -> GLOBAL_ACTION_DPAD_RIGHT })
        }
        val from = focused() ?: return rootInActiveWindow?.let { first(it) }?.performAction(AccessibilityNodeInfo.ACTION_FOCUS) == true
        val next = from.focusSearch(when (direction) { "up" -> View.FOCUS_UP; "down" -> View.FOCUS_DOWN; "left" -> View.FOCUS_LEFT; else -> View.FOCUS_RIGHT }) ?: return false
        return next.performAction(AccessibilityNodeInfo.ACTION_FOCUS) || next.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS)
    }

    private fun focused(): AccessibilityNodeInfo? = findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)

    private fun first(node: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        if (node.isFocusable && node.isVisibleToUser) return node
        for (i in 0 until node.childCount) node.getChild(i)?.let { first(it) }?.let { return it }
        return null
    }

    /** Pointer messages: move the cursor, click (tap, long-press for right, two taps for double), scroll, or tap a spot. */
    fun pointer(peerId: String, kind: String, body: JsonObject) {
        val number = { name: String -> (body[name] as? JsonPrimitive)?.doubleOrNull?.takeIf { it.isFinite() } }
        val size = resources.displayMetrics
        if (pointerOwner != peerId) {
            pressed = null
            pointerOwner = peerId
            x = size.widthPixels / 2f
            y = size.heightPixels / 2f
        }
        when (kind) {
            "move" -> {
                x = (x + step(number("dx"))).coerceIn(0f, size.widthPixels - 1f)
                y = (y + step(number("dy"))).coerceIn(0f, size.heightPixels - 1f)
                lastMove = SystemClock.uptimeMillis()
                showCursor()
            }
            // A PC sharing its mouse (4.7) places the pointer and holds buttons.
            "moveTo" -> {
                x = ((number("x") ?: return).coerceIn(0.0, 1.0) * (size.widthPixels - 1)).toFloat()
                y = ((number("y") ?: return).coerceIn(0.0, 1.0) * (size.heightPixels - 1)).toFloat()
                lastMove = SystemClock.uptimeMillis()
                showCursor()
            }
            "button" -> {
                val down = (body["down"] as? JsonPrimitive)?.booleanOrNull ?: return
                val right = (body["button"] as? JsonPrimitive)?.contentOrNull == "right"
                if (down) { pressed = Triple(x, y, SystemClock.uptimeMillis()); return }
                val (fromX, fromY, at) = pressed ?: return
                pressed = null
                val held = (SystemClock.uptimeMillis() - at).coerceIn(1, 1500)
                val moved = kotlin.math.hypot(x - fromX, y - fromY) > 12 * size.density
                when {
                    moved -> gesture(fromX, fromY, x, y, held.coerceAtLeast(100))
                    right -> gesture(x, y, x, y, 700)
                    else -> gesture(x, y, x, y, held.coerceAtMost(400))
                }
            }
            "tap" -> {
                x = ((number("x") ?: return).coerceIn(0.0, 1.0) * (size.widthPixels - 1)).toFloat()
                y = ((number("y") ?: return).coerceIn(0.0, 1.0) * (size.heightPixels - 1)).toFloat()
                gesture(x, y, x, y, 1)
            }
            "click" -> {
                val button = (body["button"] as? JsonPrimitive)?.contentOrNull
                val double = (body["double"] as? JsonPrimitive)?.booleanOrNull == true
                if (button == "right") gesture(x, y, x, y, 700)
                else {
                    val tapX = x
                    val tapY = y
                    gesture(tapX, tapY, tapX, tapY, 1)
                    if (double) cursor?.postDelayed({
                        if (instance === this && pointerOwner == peerId && allowed(this, peerId)) {
                            gesture(tapX, tapY, tapX, tapY, 1)
                        }
                    }, 120)
                }
            }
            "scroll" -> {
                // A wheel step drags the content the other way, as on a touchscreen.
                val dy = step(number("dy")).coerceIn(-600f, 600f)
                val dx = step(number("dx")).coerceIn(-600f, 600f)
                gesture(x, y, (x - dx).coerceIn(0f, size.widthPixels - 1f), (y - dy).coerceIn(0f, size.heightPixels - 1f), 150)
            }
        }
    }

    private fun gesture(fromX: Float, fromY: Float, toX: Float, toY: Float, millis: Long) {
        val path = Path().apply { moveTo(fromX, fromY); lineTo(toX, toY) }
        runCatching { dispatchGesture(GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(path, 0, millis)).build(), null, null) }
    }

    private fun showCursor() {
        val view = cursor ?: Cursor(this).also { view ->
            val params = WindowManager.LayoutParams(WindowManager.LayoutParams.WRAP_CONTENT, WindowManager.LayoutParams.WRAP_CONTENT,
                WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
                PixelFormat.TRANSLUCENT).apply { gravity = Gravity.TOP or Gravity.START }
            if (runCatching { getSystemService(WindowManager::class.java).addView(view, params) }.isFailure) return
            cursor = view
        }
        val params = view.layoutParams as WindowManager.LayoutParams
        params.x = x.toInt(); params.y = y.toInt()
        runCatching { getSystemService(WindowManager::class.java).updateViewLayout(view, params) }
        // The cursor fades away when the PC stops moving it.
        view.removeCallbacks(hideLater); view.postDelayed(hideLater, 5_000)
    }

    private val hideLater = Runnable { if (SystemClock.uptimeMillis() - lastMove >= 4_900) hideCursor() }

    private fun hideCursor() {
        pressed = null
        pointerOwner = null
        cursor?.removeCallbacks(hideLater)
        cursor?.let { runCatching { getSystemService(WindowManager::class.java).removeView(it) } }
        cursor = null
    }

    private fun publish(ready: Boolean) = ConnectionRepository.launch {
        ConnectionRepository.channelSet("input", "remote", buildJsonObject { put("ready", ready) })
    }

    /** A small arrow drawn at the pointer's position. */
    private class Cursor(context: Context) : View(context) {
        private val density = context.resources.displayMetrics.density
        private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFFFFFFF.toInt() }
        private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF000000.toInt(); style = Paint.Style.STROKE; strokeWidth = 1.5f * density }
        private val arrow = Path().apply { moveTo(0f, 0f); lineTo(0f, 18f * density); lineTo(5f * density, 13.5f * density); lineTo(12f * density, 13f * density); close() }
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) = setMeasuredDimension((14 * density).toInt(), (20 * density).toInt())
        override fun onDraw(canvas: Canvas) { canvas.drawPath(arrow, fill); canvas.drawPath(arrow, edge) }
    }
}
