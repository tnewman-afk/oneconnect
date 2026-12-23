package app.oneconnect.android

import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.inputmethodservice.InputMethodService
import android.text.InputType
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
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
        @Volatile private var current: java.lang.ref.WeakReference<RemoteKeyboard>? = null
        val instance: RemoteKeyboard? get() = current?.get()

        /** Key names shared with the desktop (crates/daemon/src/channels.rs KEYS). */
        private val KEYS = mapOf(
            "enter" to KeyEvent.KEYCODE_ENTER, "backspace" to KeyEvent.KEYCODE_DEL, "delete" to KeyEvent.KEYCODE_FORWARD_DEL,
            "escape" to KeyEvent.KEYCODE_ESCAPE, "tab" to KeyEvent.KEYCODE_TAB, "space" to KeyEvent.KEYCODE_SPACE,
            "left" to KeyEvent.KEYCODE_DPAD_LEFT, "right" to KeyEvent.KEYCODE_DPAD_RIGHT, "up" to KeyEvent.KEYCODE_DPAD_UP, "down" to KeyEvent.KEYCODE_DPAD_DOWN,
            "home" to KeyEvent.KEYCODE_MOVE_HOME, "end" to KeyEvent.KEYCODE_MOVE_END, "pageUp" to KeyEvent.KEYCODE_PAGE_UP, "pageDown" to KeyEvent.KEYCODE_PAGE_DOWN,
        )

        /** Text a PC typed: control characters other than new lines are dropped, as on the desktop. */
        fun clean(text: String): String = text.take(500).dropLastWhile { it.isHighSurrogate() }.filter { !it.isISOControl() || it == '\n' }
        fun supported(inputType: Int): Boolean {
            val variation = inputType and InputType.TYPE_MASK_VARIATION
            return when (inputType and InputType.TYPE_MASK_CLASS) {
                InputType.TYPE_CLASS_TEXT -> variation != InputType.TYPE_TEXT_VARIATION_PASSWORD &&
                    variation != InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD &&
                    variation != InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                InputType.TYPE_CLASS_NUMBER -> variation != InputType.TYPE_NUMBER_VARIATION_PASSWORD
                else -> inputType != InputType.TYPE_NULL
            }
        }
        fun keyCode(name: String): Int? = KEYS[name]
    }

    private var typing = false
    private var status: TextView? = null

    override fun onCreate() {
        super.onCreate()
        current = java.lang.ref.WeakReference(this)
    }

    override fun onDestroy() {
        if (instance === this) {
            current = null
            publish(false)
        }
        status = null
        super.onDestroy()
    }

    /** A slim bar in the app's colours: what this keyboard is for, and the way back to your own. */
    override fun onCreateInputView(): View {
        val dark = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        fun pick(night: Color, day: Color) = (if (dark) night else day).toArgb()
        fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
        fun rounded(color: Int, radius: Int) = GradientDrawable().apply { setColor(color); cornerRadius = dp(radius).toFloat() }
        val font = resources.getFont(R.font.geist)
        return LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(pick(Tokens.Dark.surfaceHigh, Tokens.Light.surfaceHigh))
            setPadding(dp(20), dp(12), dp(14), dp(12))
            addView(ImageView(context).apply { setImageResource(R.drawable.ic_oneconnect); clipToOutline = true; background = rounded(pick(Tokens.Dark.bg, Tokens.Light.text), 10) }, LinearLayout.LayoutParams(dp(32), dp(32)).apply { marginEnd = dp(12) })
            status = TextView(context).apply { typeface = font; textSize = 14f; setTextColor(pick(Tokens.Dark.text, Tokens.Light.text)) }
            addView(status, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            addView(TextView(context).apply {
                text = getString(R.string.keyboard_switch)
                typeface = font; textSize = 14f; gravity = Gravity.CENTER
                setTextColor(pick(Tokens.Dark.onAccent, Tokens.Light.onAccent))
                background = RippleDrawable(ColorStateList.valueOf(pick(Tokens.Dark.scrim, Tokens.Light.scrim)), rounded(pick(Tokens.Dark.accent, Tokens.Light.accent), 16), null)
                minHeight = dp(48); setPadding(dp(18), 0, dp(18), 0)
                isClickable = true; isFocusable = true
                accessibilityDelegate = object : View.AccessibilityDelegate() {
                    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) { super.onInitializeAccessibilityNodeInfo(host, info); info.className = android.widget.Button::class.java.name }
                }
                setOnClickListener { if (!switchToPreviousInputMethod()) getSystemService(InputMethodManager::class.java).showInputMethodPicker() }
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(12) })
        }
    }

    /** Shown with a hardware keyboard attached too: a PC types here whether or not one is. */
    override fun onEvaluateInputViewShown(): Boolean { super.onEvaluateInputViewShown(); return true }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        typing = info != null && supported(info.inputType)
        status?.setText(if (typing) R.string.keyboard_ready else R.string.keyboard_private_field)
        publish(typing)
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        typing = false
        publish(false)
        super.onFinishInputView(finishingInput)
    }

    /** Called on the main thread for a PC allowed to type here. */
    fun type(text: String): Boolean {
        if (!typing || currentInputEditorInfo?.let { supported(it.inputType) } != true) return false
        clean(text).takeIf { it.isNotEmpty() }?.let { currentInputConnection?.commitText(it, 1) }
        return true
    }

    /** Whether the key was typed; other keys go to remote control. */
    fun key(name: String): Boolean {
        val code = keyCode(name) ?: return false
        if (isInputViewShown && (!typing || currentInputEditorInfo?.let { supported(it.inputType) } != true)) return true
        if (!typing) return false
        sendDownUpKeyEvents(code)
        return true
    }

    private fun publish(active: Boolean) = ConnectionRepository.launch {
        ConnectionRepository.channelSet("input", "keyboard", buildJsonObject { put("active", active) })
    }
}
