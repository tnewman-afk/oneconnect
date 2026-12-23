package app.oneconnect.android

import android.Manifest
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.IOnPrimaryClipChangedListener
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.util.Log
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import kotlin.system.exitProcess

/**
 * Runs in a process of its own that Shizuku starts as Android's shell user,
 * the same rights `adb shell` has, and only after the person allowed it. It
 * can do the jobs in IPhoneHelper.aidl and nothing else: every command below
 * is fixed, names OneConnect as its target, and never passes through a shell.
 */
class PhoneHelper : IPhoneHelper.Stub() {
    private val user = android.os.Process.myUid() / 100_000
    private var stopWatching: (() -> Unit)? = null
    private val lock = ReentrantLock()
    private val changed = lock.newCondition()
    private var serving: IBinder? = null
    private var keep = false
    private var ending = false
    private var servedSince = 0L
    private var attempts = 0

    /**
     * Some phones stop an app and its services when it is swiped away, and
     * Android then ignores every restart the app itself could ask for. This
     * process isn't part of the app, so it lives on and hears of it at once.
     */
    override fun serve(app: IBinder?, keep: Boolean) {
        app ?: return
        lock.withLock {
            this.keep = keep
            if (keep) ending = false
            changed.signalAll()
            if (serving == app) return
            serving = app
            servedSince = SystemClock.elapsedRealtime()
        }
        runCatching { app.linkToDeath({ gone(app) }, 0) }.onFailure { gone(app) }
    }

    private fun gone(app: IBinder) {
        val again = lock.withLock {
            if (serving != app) return
            serving = null
            // An app that keeps ending right after it starts is tried less and less often.
            if (SystemClock.elapsedRealtime() - servedSince > SETTLED_MS) attempts = 0
            keep
        }
        if (!again) destroy()
        thread {
            while (true) {
                if (!stillGone(restartDelay(attempts++))) return@thread
                if (run("pm", "path", "--user", "$user", PACKAGE).code != 0) destroy() // Uninstalled.
                run("am", "start-foreground-service", "--user", "$user", "-a", ConnectionService.RESUME, "-n", "$PACKAGE/.ConnectionService")
                    .problem().let { if (it.isNotEmpty()) Log.w(TAG, "restart: $it") }
                if (!stillGone(ANSWER_MS)) return@thread
            }
        }
    }

    /** Sleeps until [ms] passed or the app is back or no longer wanted; nothing wakes in between. */
    private fun stillGone(ms: Long): Boolean = lock.withLock {
        var left = TimeUnit.MILLISECONDS.toNanos(ms)
        while (serving == null && keep && left > 0) left = changed.awaitNanos(left)
        serving == null && keep
    }

    override fun end() {
        lock.withLock { keep = false; ending = true; changed.signalAll() }
        thread {
            for (wait in END_CHECKS_MS) {
                val over = lock.withLock {
                    var left = TimeUnit.MILLISECONDS.toNanos(wait)
                    while (ending && left > 0) left = changed.awaitNanos(left)
                    !ending
                }
                if (over) return@thread // Turned on again.
                // The app leaves by itself; this is for one Android froze first. Only ends processes Android itself could end now; the app's death ends this one, in gone().
                // While the panel is open Android holds the tile, and would start OneConnect again for it.
                if ("PauseTileService" !in run("dumpsys", "activity", "services", PACKAGE).output) run("am", "kill", "--user", "$user", PACKAGE)
            }
            if (lock.withLock { ending }) destroy()
        }
    }

    override fun addTile(): Boolean {
        fun there() = "PauseTileService" in secure("sysui_qs_tiles")
        return there() || (run("cmd", "statusbar", "add-tile", "$PACKAGE/.PauseTileService").problem().isEmpty() && there())
    }

    override fun destroy() {
        stopWatching?.invoke()
        exitProcess(0)
    }

    override fun setUp(job: String): String = runCatching {
        when (job) {
            in GRANTABLE -> grant(job)
            JOB_BATTERY -> battery()
            JOB_LISTENER -> run("cmd", "notification", "allow_listener", LISTENER, "$user").problem()
            JOB_KEYBOARD -> run("ime", "enable", "--user", "$user", KEYBOARD).problem()
            JOB_REMOTE -> remoteControl()
            JOB_AUTOSTART -> xiaomiAutostart()
            JOB_POWER_POLICY -> xiaomiPowerPolicy()
            else -> "unknown job" // not interface text
        }
    }.getOrElse { it.toString() }.also { if (it.isNotEmpty()) Log.w(TAG, "$job: $it") }

    private fun grant(permission: String): String = run("pm", "grant", "--user", "$user", PACKAGE, permission).problem()

    /** Out of Doze's reach and free to run in the background; the rest helps where the phone has it. */
    private fun battery(): String {
        val exempt = run("cmd", "deviceidle", "whitelist", "+$PACKAGE")
        val background = run("cmd", "appops", "set", "--user", "$user", PACKAGE, "RUN_ANY_IN_BACKGROUND", "allow")
        run("cmd", "appops", "set", "--user", "$user", PACKAGE, "RUN_IN_BACKGROUND", "allow")
        run("am", "set-standby-bucket", "--user", "$user", PACKAGE, "active")
        uid()?.let { run("cmd", "netpolicy", "add", "restrict-background-whitelist", it) }
        return exempt.problem().ifEmpty { background.problem() }
    }

    private fun uid(): String? = run("cmd", "package", "list", "packages", "-U", "--user", "$user", PACKAGE).output
        .lineSequence().firstOrNull { it.startsWith("package:$PACKAGE ") }?.substringAfter("uid:", "")?.trim()?.takeIf { it.isNotEmpty() && it.all(Char::isDigit) }

    /** Adds this service to the ones already on; another app's accessibility service is never dropped. */
    private fun remoteControl(): String {
        val now = secure("enabled_accessibility_services")
        val services = now.split(':').filter { it.isNotBlank() }
        if (services.none { it == REMOTE || it == REMOTE_FULL }) {
            putSecure("enabled_accessibility_services", (services + REMOTE_FULL).joinToString(":")).problem().let { if (it.isNotEmpty()) return it }
        }
        return putSecure("accessibility_enabled", "1").problem()
    }

    /** MIUI and HyperOS keep Autostart as an app op of their own. Read back, because an unknown op can look accepted. */
    private fun xiaomiAutostart(): String {
        run("cmd", "appops", "set", "--user", "$user", PACKAGE, XIAOMI_AUTOSTART_OP, "allow")
        val now = run("cmd", "appops", "get", "--user", "$user", PACKAGE, XIAOMI_AUTOSTART_OP)
        return if (now.code == 0 && "allow" in now.output) "" else "not confirmed: ${now.output.take(200)}" // not interface text
    }

    /** "No restrictions" in Xiaomi's battery saver, kept by its own provider. */
    private fun xiaomiPowerPolicy(): String {
        val mine = "pkgName='$PACKAGE'"
        fun query() = run("content", "query", "--user", "$user", "--uri", XIAOMI_POWER, "--projection", "pkgName:bgControl", "--where", mine)
        val exists = "pkgName=$PACKAGE" in query().output
        if (exists) run("content", "update", "--user", "$user", "--uri", XIAOMI_POWER, "--bind", "bgControl:s:noRestrict", "--where", mine)
        else run("content", "insert", "--user", "$user", "--uri", XIAOMI_POWER, "--bind", "userId:i:$user", "--bind", "pkgName:s:$PACKAGE", "--bind", "bgControl:s:noRestrict")
        val now = query()
        return if ("bgControl=noRestrict" in now.output) "" else "not confirmed: ${now.output.take(200)}" // not interface text
    }

    override fun lockScreen(): Boolean {
        // The window manager's own lock works even when the screen locks only after a delay.
        val locked = runCatching {
            val window = stub("android.view.IWindowManager", "window")
            window.javaClass.methods.first { it.name == "lockNow" }.invoke(window, null)
        }.isSuccess
        val slept = run("input", "keyevent", "223").code == 0 // KEYCODE_SLEEP
        return locked || slept
    }

    override fun openLink(url: String): Boolean {
        val address = url.trim()
        if (!isLink(address) || address.length > 2048) return false
        return run("am", "start", "--user", "$user", "-a", "android.intent.action.VIEW", "-c", "android.intent.category.BROWSABLE",
            "-f", "0x10000000", "-d", address).problem().isEmpty()
    }

    override fun borrowKeyboard(): String? {
        val now = secure("default_input_method")
        if (now == KEYBOARD) return null
        if (run("ime", "enable", "--user", "$user", KEYBOARD).code != 0) return null
        if (run("ime", "set", "--user", "$user", KEYBOARD).code != 0) return null
        return now.takeIf(::keyboardId)
    }

    override fun returnKeyboard(previous: String): Boolean =
        keyboardId(previous) && secure("default_input_method") == KEYBOARD && run("ime", "set", "--user", "$user", previous).code == 0

    override fun watchClipboard(watcher: IClipboardWatcher?): Boolean {
        stopWatching?.invoke()
        stopWatching = null
        watcher ?: return true
        return runCatching {
            val clipboard = stub("android.content.IClipboard", "clipboard")
            val listener = object : IOnPrimaryClipChangedListener.Stub() {
                override fun dispatchPrimaryClipChanged() {
                    val text = runCatching { copiedText(invoke(clipboard, "getPrimaryClip", null) as? ClipData) }.getOrNull() ?: return
                    runCatching { watcher.copied(text) }
                }
            }
            invoke(clipboard, "addPrimaryClipChangedListener", listener)
            stopWatching = { runCatching { invoke(clipboard, "removePrimaryClipChangedListener", listener) } }
            true
        }.getOrElse { Log.w(TAG, "clipboard: $it"); false }
    }

    /**
     * Calls a clipboard method as the shell package. Android has added
     * arguments over the years (attribution tag, user, device), always in the
     * same order, so they are filled in by type.
     */
    private fun invoke(clipboard: Any, name: String, listener: IOnPrimaryClipChangedListener?): Any? {
        val method = clipboard.javaClass.methods.filter { it.name == name }.maxByOrNull { it.parameterCount } ?: error("no $name") // not interface text
        var strings = 0
        var numbers = 0
        val arguments = method.parameterTypes.map { type ->
            when {
                type == String::class.java -> if (strings++ == 0) SHELL else null
                type == Int::class.javaPrimitiveType -> if (numbers++ == 0) user else 0
                type == Boolean::class.javaPrimitiveType -> false
                type.isInstance(listener) -> listener
                else -> null
            }
        }
        return method.invoke(clipboard, *arguments.toTypedArray())
    }

    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun stub(type: String, service: String): Any {
        val binder = Class.forName("android.os.ServiceManager").getMethod("getService", String::class.java).invoke(null, service) as IBinder
        return Class.forName("$type\$Stub").getMethod("asInterface", IBinder::class.java).invoke(null, binder)!!
    }

    private data class Result(val code: Int, val output: String) {
        /** Empty when it worked. Some tools print a failure and still exit with 0. */
        fun problem() = if (code == 0 && FAILURES.none { it in output }) "" else output.trim().take(300).ifEmpty { "exit $code" }
    }

    private fun secure(name: String) = run("settings", "--user", "$user", "get", "secure", name).output.trim().takeUnless { it == "null" }.orEmpty()
    private fun putSecure(name: String, value: String) = run("settings", "--user", "$user", "put", "secure", name, value)

    private fun run(vararg command: String): Result {
        val process = ProcessBuilder(*command).redirectErrorStream(true).start()
        process.outputStream.close()
        val output = StringBuilder()
        val reader = thread(isDaemon = true) { runCatching { process.inputStream.bufferedReader().use { output.append(it.readText()) } } }
        if (!process.waitFor(10, TimeUnit.SECONDS)) { process.destroyForcibly(); return Result(-1, "timed out") } // not interface text
        reader.join(1_000)
        return Result(process.exitValue(), output.toString())
    }

    companion object {
        private const val TAG = "OneConnectHelper"
        private const val PACKAGE = "app.oneconnect.android"
        private const val SHELL = "com.android.shell"
        private const val LISTENER = "$PACKAGE/$PACKAGE.PhoneListener"
        private const val KEYBOARD = "$PACKAGE/.RemoteKeyboard"
        private const val REMOTE = "$PACKAGE/.RemoteControl"
        private const val REMOTE_FULL = "$PACKAGE/$PACKAGE.RemoteControl"
        private const val XIAOMI_AUTOSTART_OP = "10008"
        private const val XIAOMI_POWER = "content://com.miui.powerkeeper.configure/userTable"
        private val FAILURES = listOf("Exception", "Error:", "Unknown command", "Failure") // not interface text

        const val JOB_BATTERY = "battery"
        const val JOB_LISTENER = "listener"
        const val JOB_KEYBOARD = "keyboard"
        const val JOB_REMOTE = "remote"
        const val JOB_AUTOSTART = "autostart"
        const val JOB_POWER_POLICY = "powerPolicy"

        /** Permissions Android would otherwise ask for one by one; the helper grants no others. */
        val GRANTABLE: Set<String> = buildSet {
            add(Manifest.permission.CAMERA)
            add(Manifest.permission.READ_CONTACTS)
            if (Build.VERSION.SDK_INT >= 31) add(Manifest.permission.BLUETOOTH_CONNECT)
            if (Build.VERSION.SDK_INT >= 33) { add(Manifest.permission.POST_NOTIFICATIONS); add(Manifest.permission.READ_MEDIA_IMAGES) }
            else add(Manifest.permission.READ_EXTERNAL_STORAGE)
            if (Build.VERSION.SDK_INT >= 37) add(LocalNetworkAccess.PERMISSION)
        }

        private val END_CHECKS_MS = longArrayOf(45_000, 60_000, 300_000)
        private const val SETTLED_MS = 60_000L
        /** How long the app may take to start and report back. */
        private const val ANSWER_MS = 10_000L
        private val RESTART_DELAYS = longArrayOf(500, 3_000, 10_000, 30_000, 60_000, 300_000)
        fun restartDelay(attempt: Int) = RESTART_DELAYS[attempt.coerceIn(0, RESTART_DELAYS.lastIndex)]

        /** An input method id as Android writes one, so nothing else reaches `ime set`. */
        fun keyboardId(value: String) = value.length <= 200 && Regex("[A-Za-z0-9_.]+/[A-Za-z0-9_.$]+").matches(value)

        /** Text worth sharing from a copy: short enough, and not marked sensitive by a password manager. */
        fun copiedText(clip: ClipData?): String? {
            clip ?: return null
            if (clip.description?.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true) return null
            return clip.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()?.takeIf(::shareableText)
        }
    }
}
