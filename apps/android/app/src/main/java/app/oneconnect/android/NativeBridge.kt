package app.oneconnect.android

/** The foreground service owns the Rust engine. Calls run on Dispatchers.IO. */
object NativeBridge {
    init { System.loadLibrary("oneconnect_android") }
    external fun transact(request: String): String
    external fun generateIdentity(): Array<ByteArray>
    external fun startWithIdentity(request: String, certificate: ByteArray, privateKey: ByteArray): String
    /** Blocks until engine state is newer than [since] or the timeout passes. Never call on Main. */
    external fun awaitEvents(since: Long, timeoutMs: Long): String
}
