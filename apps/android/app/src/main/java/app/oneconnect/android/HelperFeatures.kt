package app.oneconnect.android

import android.content.Context
import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A device this phone allows asked it to lock its screen, or to open [url]. */
internal data class PhoneRequest(val peerId: String, val kind: String, val url: String? = null)

/**
 * What the Shizuku helper adds while connections run: text copied in any app
 * reaches devices with shared clipboard, and devices this phone allows can
 * lock it or open a link on it. All of it ends when Shizuku stops.
 */
internal class HelperFeatures(private val context: Context, private val scope: CoroutineScope) : AutoCloseable {
    private val jobs = mutableListOf<Job>()
    private val watcher = object : IClipboardWatcher.Stub() {
        override fun copied(text: String?) {
            text?.takeIf(::shareableText)?.let { copied -> scope.launch(Dispatchers.Main) { ClipboardSync.send(copied) } }
        }
    }

    fun start() {
        val ready = ShizukuLink.state.map { it == ShizukuLink.State.READY }.distinctUntilChanged()
        jobs += scope.launch {
            ready.collectLatest { on ->
                // Connected devices see Lock and Open links come and go with the helper.
                ConnectionRepository.setFeatures(if (on) listOf("lock", "open") else emptyList())
                ConnectionRepository.channelSet("input", "autoKeyboard", kotlinx.serialization.json.buildJsonObject { put("ready", kotlinx.serialization.json.JsonPrimitive(on)) })
                if (on) { PowerOff.restore(context); PhoneSetup.repair(context) }
            }
        }
        jobs += scope.launch {
            val wanted = ConnectionRepository.state.map { state -> state.snapshot.peers.filter { it.paired && it.online && it.permissions.syncClipboard }.map { it.id }.toSet() }.distinctUntilChanged()
            ready.combine(wanted) { on, peers -> if (on && enabled(context)) peers else emptySet() }.distinctUntilChanged().collectLatest { peers ->
                if (peers.isEmpty()) { if (watching) { watching = false; ShizukuLink.ask(false) { it.watchClipboard(null) } } }
                else {
                    withContext(Dispatchers.Main) { ClipboardSync.ready(ConnectionRepository.state.value.snapshot.peers) }
                    if (!watching) watching = ShizukuLink.ask(false) { it.watchClipboard(watcher) }
                }
            }
        }
        jobs += scope.launch {
            val paired = ConnectionRepository.state.map { state -> state.snapshot.peers.any { it.paired } }.distinctUntilChanged()
            combine(ready, paired, keepRunning(context)) { on, any, wanted -> on to (any && wanted) }.distinctUntilChanged()
                .collectLatest { (on, keep) -> if (on) ShizukuLink.keepRunning(keep) }
        }
        jobs += scope.launch { ConnectionRepository.phoneRequests.collect(::handle) }
    }

    private suspend fun handle(request: PhoneRequest) {
        val done = when (request.kind) {
            "lock" -> ShizukuLink.ask(false) { it.lockScreen() }
            "open" -> request.url != null && ShizukuLink.ask(false) { it.openLink(request.url) }
            else -> return
        }
        ConnectionRepository.finishAction(request.peerId, request.kind, if (done) null else context.getString(R.string.phone_helper_unavailable))
    }

    override fun close() {
        jobs.forEach { it.cancel() }
        jobs.clear()
        if (watching) { watching = false; ConnectionRepository.launch { ShizukuLink.ask(false) { it.watchClipboard(null) } } }
    }

    @Volatile private var watching = false

    companion object {
        private const val PREF = "background_clipboard"
        private const val KEEP = "keep_running"
        private val keep = MutableStateFlow<Boolean?>(null)
        fun keepRunning(context: Context) = keep.map { it ?: keepsRunning(context) }
        fun keepsRunning(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getBoolean(KEEP, true)
        fun setKeepRunning(context: Context, on: Boolean) {
            context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putBoolean(KEEP, on).apply()
            keep.value = on
        }
        fun enabled(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).getBoolean(PREF, true)
        fun setEnabled(context: Context, on: Boolean) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE).edit().putBoolean(PREF, on).apply()
    }
}

/**
 * Typing from a PC goes through the OneConnect keyboard. With the helper it is
 * switched to when the PC starts typing and the person's own keyboard comes
 * back after a pause, so nobody changes keyboards by hand. Password fields
 * stay blocked: the keyboard itself refuses them.
 */
internal object KeyboardLoan {
    private const val PREVIOUS = "borrowed_from_keyboard"
    private const val PAUSE_MS = 20_000L
    private var lastTyped = 0L
    private var returning: Job? = null
    private fun prefs(context: Context) = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)

    /** Runs [type] once the keyboard is in place. Called in order, for one message at a time. */
    suspend fun typing(context: Context, type: () -> Boolean) {
        if (withContext(Dispatchers.Main) { type() }) { typed(context); return }
        if (ShizukuLink.state.value != ShizukuLink.State.READY || prefs(context).contains(PREVIOUS)) return
        val previous = ShizukuLink.ask<String?>(null) { it.borrowKeyboard() } ?: return
        prefs(context).edit().putString(PREVIOUS, previous).apply()
        typed(context)
        // The new keyboard needs a moment to attach to the field.
        repeat(20) {
            delay(100)
            if (withContext(Dispatchers.Main) { type() }) { typed(context); return }
        }
    }

    private fun typed(context: Context) {
        lastTyped = SystemClock.elapsedRealtime()
        if (returning?.isActive == true || !prefs(context).contains(PREVIOUS)) return
        returning = ConnectionRepository.launch {
            while (SystemClock.elapsedRealtime() - lastTyped < PAUSE_MS) delay(PAUSE_MS / 4)
            giveBack(context)
        }
    }

    /** Also run when connections start, in case the app was stopped mid-loan. */
    suspend fun giveBack(context: Context) {
        val previous = prefs(context).getString(PREVIOUS, null) ?: return
        if (ShizukuLink.helper() == null) return
        ShizukuLink.ask(false) { it.returnKeyboard(previous) }
        prefs(context).edit().remove(PREVIOUS).apply()
    }
}
