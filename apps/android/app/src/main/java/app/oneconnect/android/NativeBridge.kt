package app.oneconnect.android

/** The foreground service owns the Rust engine. Calls run on Dispatchers.IO. */
object NativeBridge {
    init { System.loadLibrary("oneconnect_android") }
    external fun transact(request: String): String
    external fun generateIdentity(): Array<ByteArray>
    external fun startWithIdentity(request: String, certificate: ByteArray, privateKey: ByteArray): String
}
