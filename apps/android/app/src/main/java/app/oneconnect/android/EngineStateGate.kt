package app.oneconnect.android

import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Serialize native effects with the state and file ownership they publish. */
internal class EngineStateGate {
    private val mutex = Mutex()

    // The block is deliberately synchronous: native results must be committed before suspension.
    suspend fun <T> transaction(block: () -> T): T = mutex.withLock { block() }

    suspend fun <T> readAndCommit(read: () -> T, commit: (T) -> Unit) {
        transaction { commit(read()) }
    }
}
