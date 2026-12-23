package app.oneconnect.android

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Binder
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import rikka.shizuku.Shizuku

/**
 * OneConnect's connection to Shizuku: whether it is there, running and
 * allowed, and the helper process it runs for us ([PhoneHelper]). Everything
 * works without it; with it, setup takes one tap and a few things Android
 * keeps from ordinary apps become possible.
 */
internal object ShizukuLink {
    /** Not on this phone; installed but not started; waiting for the person's answer; refused for good; ready. */
    enum class State { MISSING, STOPPED, ASK, REFUSED, READY }

    private const val PERMISSION = "moe.shizuku.manager.permission.API_V23"
    private const val MANAGER = "moe.shizuku.privileged.api"
    private const val REQUEST = 71
    private val mutable = MutableStateFlow(State.MISSING)
    val state = mutable.asStateFlow()

    private var app: Context? = null
    private val gate = Mutex()
    @Volatile private var helper: IPhoneHelper? = null
    private var connection: ServiceConnection? = null
    /** Dies with this process, which is how the helper knows. */
    private val alive = Binder()
    @Volatile private var keep = false

    /** Whether the helper starts connections again when this app is closed or stopped. */
    suspend fun keepRunning(on: Boolean) {
        keep = on
        // Nothing to switch off when no helper runs.
        if (on) ask(Unit) { it.serve(alive, true) } else withContext(Dispatchers.IO) { runCatching { helper?.serve(alive, false) } }
    }

    /** Safe to call from every entry point; listens once per process. */
    @Synchronized fun attach(context: Context) {
        if (app == null) {
            app = context.applicationContext
            val main = Handler(Looper.getMainLooper())
            Shizuku.addBinderReceivedListenerSticky({ refresh() }, main)
            Shizuku.addBinderDeadListener({ helper = null; refresh() }, main)
            Shizuku.addRequestPermissionResultListener({ _, _ -> refresh() }, main)
        }
        refresh()
    }

    /** Off: the running helper, if any, sees this process out and ends too. Never starts one. */
    suspend fun end() {
        keep = false
        withContext(Dispatchers.IO) { runCatching { helper?.takeIf { it.asBinder().pingBinder() }?.end() } }
    }

    fun refresh() {
        val context = app ?: return
        mutable.value = runCatching {
            when {
                !Shizuku.pingBinder() -> if (manager(context) == null) State.MISSING else State.STOPPED
                Shizuku.isPreV11() -> State.STOPPED
                Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED -> State.READY
                Shizuku.shouldShowRequestPermissionRationale() -> State.REFUSED
                else -> State.ASK
            }
        }.getOrDefault(State.STOPPED)
        if (mutable.value != State.READY) helper = null
    }

    fun ask() { runCatching { Shizuku.requestPermission(REQUEST) }.onFailure { refresh() } }

    /** The app that owns Shizuku's permission: the original or a build of it under another name. */
    private fun manager(context: Context): String? =
        runCatching { context.packageManager.getPermissionInfo(PERMISSION, 0).packageName }.getOrNull()
            ?: runCatching { context.packageManager.getPackageInfo(MANAGER, 0).packageName }.getOrNull()

    /** Shizuku itself, or where to get it. */
    fun openIntent(context: Context): Intent =
        manager(context)?.let(context.packageManager::getLaunchIntentForPackage)
            ?: Intent(Intent.ACTION_VIEW, Uri.parse("https://shizuku.rikka.app/download/"))

    /** The helper process, started when first needed; null when Shizuku isn't ready. */
    suspend fun helper(): IPhoneHelper? = withContext(Dispatchers.IO) {
        gate.withLock {
            helper?.takeIf { it.asBinder().pingBinder() }?.let { return@withLock it }
            helper = null
            val context = app ?: return@withLock null
            if (state.value != State.READY) return@withLock null
            val arrived = CompletableDeferred<IPhoneHelper?>()
            val next = object : ServiceConnection {
                override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
                    val found = binder?.takeIf { it.pingBinder() }?.let(IPhoneHelper.Stub::asInterface)
                    helper = found
                    runCatching { found?.serve(alive, keep) }
                    arrived.complete(found)
                }
                override fun onServiceDisconnected(name: ComponentName?) { helper = null }
            }
            // A new install replaces a helper that outlived the old one.
            val version = runCatching { context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime.div(1_000).toInt() }.getOrDefault(1)
            val arguments = Shizuku.UserServiceArgs(ComponentName(context.packageName, PhoneHelper::class.java.name))
                .daemon(true).processNameSuffix("helper").tag("helper").version(version)
            runCatching { Shizuku.bindUserService(arguments, next) }.onFailure { return@withLock null }
            connection = next // Kept: Shizuku calls it again when the helper restarts.
            withTimeoutOrNull(15_000) { arrived.await() }
        }
    }

    /** One call to the helper; [otherwise] when it isn't there or the call fails. */
    suspend fun <T> ask(otherwise: T, call: (IPhoneHelper) -> T): T = withContext(Dispatchers.IO) {
        val service = helper() ?: return@withContext otherwise
        runCatching { call(service) }.getOrDefault(otherwise)
    }
}
