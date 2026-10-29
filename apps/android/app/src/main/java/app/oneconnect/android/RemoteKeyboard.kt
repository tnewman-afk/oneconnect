package app.oneconnect.android

import android.inputmethodservice.InputMethodService
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * The OneConnect keyboard (plan §14, Phase 4, 4.4). While it is the chosen
 * keyboard, text and keys from a PC this phone lets type here go into the
 * focused field; no custom typing surface is needed. Its bar says so and
 * switches back to the usual keyboard. PCs that may type see whether it is ready.
 */
class RemoteKeyboard : InputMethodService() {
    companion object {
        @Volatile var instance: RemoteKeyboard? = null
            private set

        /** Key names shared with the desktop (crates/daemon/src/channels.rs KEYS). */
        private val KEYS = mapOf(
            "enter" to KeyEvent.KEYCODE_ENTER, "backspace" to KeyEvent.KEYCODE_DEL, "delete" to KeyEvent.KEYCODE_FORWARD_DEL,
            "escape" to KeyEvent.KEYCODE_ESCAPE, "tab" to KeyEvent.KEYCODE_TAB, "space" to KeyEvent.KEYCODE_SPACE,
            "left" to KeyEvent.KEYCODE_DPAD_LEFT, "right" to KeyEvent.KEYCODE_DPAD_RIGHT, "up" to KeyEvent.KEYCODE_DPAD_UP, "down" to KeyEvent.KEYCODE_DPAD_DOWN,
            "home" to KeyEvent.KEYCODE_MOVE_HOME, "end" to KeyEvent.KEYCODE_MOVE_END, "pageUp" to KeyEvent.KEYCODE_PAGE_UP, "pageDown" to KeyEvent.KEYCODE_PAGE_DOWN,
        )

        /** Text a PC typed: control characters other than new lines are dropped, as on the desktop. */
        fun clean(text: String): String = text.take(500).filter { !it.isISOControl() || it == '\n' }
        fun keyCode(name: String): Int? = KEYS[name]
    }

    private var typing = false

    override fun onCreate() {
        super.onCreate()
        instance = this
    }

    override fun onDestroy() {
        instance = null
        publish(false)
        super.onDestroy()
    }

    override fun onCreateInputView(): View = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        val padding = (12 * resources.displayMetrics.density).toInt()
        setPadding(padding, padding, padding, padding)
        addView(TextView(context).apply { text = getString(R.string.keyboard_ready) }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        addView(Button(context).apply {
            text = getString(R.string.keyboard_switch)
            setOnClickListener { if (!switchToPreviousInputMethod()) getSystemService(InputMethodManager::class.java).showInputMethodPicker() }
        })
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        typing = true
        publish(true)
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        typing = false
        publish(false)
        super.onFinishInputView(finishingInput)
    }

    /** Called on the main thread for a PC allowed to type here. */
    fun type(text: String): Boolean {
        if (!typing) return false
        clean(text).takeIf { it.isNotEmpty() }?.let { currentInputConnection?.commitText(it, 1) }
        return true
    }

    /** Whether the key was typed; other keys go to remote control. */
    fun key(name: String): Boolean {
        val code = keyCode(name)?.takeIf { typing } ?: return false
        sendDownUpKeyEvents(code)
        return true
    }

    private fun publish(active: Boolean) = ConnectionRepository.launch {
        ConnectionRepository.channelSet("input", "keyboard", buildJsonObject { put("active", active) })
    }
}
