package app.oneconnect.android

import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Send clipboard from the Quick Settings tile or the app shortcut. Android
 * lets only the focused app read the clipboard, so this invisible activity
 * reads it once it has focus, sends it, and closes.
 */
class ClipboardActivity : ComponentActivity() {
    private var sent = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (StartOnBoot.paused(this)) { sent = true; finishWith(getString(R.string.phone_paused)); return }
        if (!ConnectionRepository.state.value.running) ContextCompat.startForegroundService(this, Intent(this, ConnectionService::class.java))
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || sent) return
        sent = true
        val text = runCatching { getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString() }.getOrNull().orEmpty()
        lifecycleScope.launch {
            if (!shareableText(text)) { finishWith(getString(R.string.clipboard_empty)); return@launch }
            // Wait briefly for a connection when the tile starts OneConnect.
            val online = withTimeoutOrNull(4000) {
                ConnectionRepository.state.first { state -> state.running && state.snapshot.peers.any { it.paired && it.online } }
            }?.snapshot?.peers?.filter { it.paired && it.online }.orEmpty()
            when (online.size) {
                0 -> finishWith(getString(R.string.phone_no_connected_device))
                1 -> {
                    ConnectionRepository.sendText(online.single().id, text, "clipboard")
                    finishWith(getString(R.string.phone_clipboard_sent_to, online.single().name))
                }
                // Several devices: let the person choose, with the text ready to send.
                else -> {
                    startActivity(Intent(this@ClipboardActivity, MainActivity::class.java).setAction(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text))
                    finish()
                }
            }
        }
    }

    private fun finishWith(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
        finish()
    }
}
