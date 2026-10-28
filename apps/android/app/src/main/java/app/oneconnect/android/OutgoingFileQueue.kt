package app.oneconnect.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.withTimeout
import java.util.UUID

internal data class FilePreparation(val fileName: String, val bytes: Long = 0, val totalBytes: Long? = null, val status: String = "preparing")
internal class FileQueueExpiredException : UiTextException(uiText(R.string.phone_queue_expired))
internal const val FILE_QUEUE_LIFETIME_MS = 7L * 24 * 60 * 60 * 1000
internal class FileQueueStoppedException(text: UiText) : UiTextException(text)

internal fun hasOutgoingCapacity(snapshot: Snapshot, peerId: String): Boolean {
    val peer = snapshot.peers.find { it.id == peerId && it.paired }
        ?: throw FileQueueStoppedException(uiText(R.string.phone_queue_unpaired))
    if (!peer.online) return false
    return snapshot.transfers.count { it.direction == "send" && !it.isFinished() } < 4 && snapshot.transfers.count { !it.isFinished() } < 16
}

/** Wait on engine events without polling, and retain one deadline for the whole selection. */
internal suspend fun awaitOutgoingCapacity(states: Flow<AppState>, peerId: String, remainingMs: Long, onWaiting: (String) -> Unit) {
    val ready = withTimeoutOrNull(remainingMs.coerceAtLeast(0)) {
        states.map { state ->
            if (!state.running) throw FileQueueStoppedException(uiText(R.string.phone_queue_stopped))
            hasOutgoingCapacity(state.snapshot, peerId).also { ready ->
                if (!ready) onWaiting(if (state.snapshot.peers.any { it.id == peerId && it.online }) "waiting" else "waiting_device")
            }
        }.first { it }
    }
    if (ready != true) throw FileQueueExpiredException()
}

/** One staged source at a time; only a native terminal event advances the queue. */
internal class OutgoingFileQueue<T>(
    private val scope: CoroutineScope,
    private val dispatch: suspend (T, (FilePreparation) -> Unit, (String) -> Unit) -> Unit,
    private val awaitTransfer: suspend (String) -> Transfer,
    private val cancelTransfer: suspend (String) -> Unit,
    private val publish: (SendQueueState) -> Unit,
    private val onFinished: (List<T>) -> Unit = {},
) {
    private val lock = Any()
    private var state = SendQueueState()
    private var worker: Job? = null
    val active: Boolean get() = synchronized(lock) { state.active }

    fun submit(peerId: String, peerName: String, selected: List<T>): Boolean {
        require(selected.isNotEmpty() && selected.size <= MAX_FILES) // Callers report this first.
        val files = selected.toList()
        val job = synchronized(lock) {
            if (state.active) return false
            state = SendQueueState(files.mapIndexed { index, _ -> QueuedFile(UUID.randomUUID().toString(), peerId, peerName, "") }, active = true)
            publish(state)
            scope.launch(start = CoroutineStart.LAZY) { run(files) }.also { job ->
                worker = job
                job.invokeOnCompletion {
                    synchronized(lock) {
                        // Cancellation can arrive before a lazy worker enters its finally block.
                        if (worker === job) {
                            onFinished(files)
                            worker = null
                            state = state.copy(active = false, cancelling = false, files = state.files.map { file ->
                                if (file.transferId == null) file.copy(status = "cancelled") else file
                            })
                            publish(state)
                        }
                    }
                }
            }
        }
        job.start()
        return true
    }

    fun cancel() {
        val job = synchronized(lock) {
            if (!state.active || state.cancelling) return
            state = state.copy(cancelling = true)
            publish(state)
            worker
        }
        job?.cancel()
    }

    private fun update(index: Int, change: (QueuedFile) -> QueuedFile) = synchronized(lock) {
        state = state.copy(files = state.files.mapIndexed { i, file -> if (i == index) change(file) else file })
        publish(state)
    }

    private suspend fun run(selected: List<T>) {
        var index = 0
        var ownedTransfer: String? = null
        suspend fun settleOwned(): String? {
            return ownedTransfer?.let { id ->
                try {
                    // A completion can win this race; preserve its authoritative status.
                    runCatching { cancelTransfer(id) }
                    val terminal = withTimeout(10_000) { awaitTransfer(id) }
                    update(index) { it.copy(status = terminal.status, fileName = terminal.fileName, totalBytes = terminal.totalBytes, error = terminal.error?.let(UiText::Raw)) }
                    terminal.status
                } catch (error: Exception) {
                    update(index) { it.copy(status = "interrupted", error = uiText(R.string.phone_queue_result_unknown)) }
                    "interrupted"
                }
            }
        }
        try {
            for (position in selected.indices) {
                index = position
                ownedTransfer = null
                try {
                    update(index) { it.copy(status = "preparing") }
                    dispatch(selected[index], { progress ->
                        update(index) { it.copy(fileName = progress.fileName.ifEmpty { it.fileName }, preparedBytes = progress.bytes, totalBytes = progress.totalBytes, status = progress.status) }
                    }, { id ->
                        // This callback runs before dispatch can suspend or discard its result.
                        ownedTransfer = id
                        update(index) { it.copy(transferId = id, status = "sending") }
                    })
                    val terminal = awaitTransfer(ownedTransfer ?: throw UiTextException(uiText(R.string.phone_transfer_not_started)))
                    update(index) { it.copy(status = terminal.status, fileName = terminal.fileName, totalBytes = terminal.totalBytes, error = terminal.error?.let(UiText::Raw)) }
                    if (terminal.status == "failed") break
                } catch (error: CancellationException) {
                    throw error
                } catch (error: FileQueueExpiredException) {
                    synchronized(lock) {
                        state = state.copy(files = state.files.mapIndexed { i, file ->
                            if (i >= index && file.transferId == null) file.copy(status = "failed", error = error.text) else file
                        })
                        publish(state)
                    }
                    break
                } catch (error: FileQueueStoppedException) {
                    if (ownedTransfer != null) withContext(NonCancellable) { settleOwned() }
                    else update(index) { it.copy(status = "failed", error = error.text) }
                    break
                } catch (error: Exception) {
                    if (ownedTransfer != null) {
                        val status = withContext(NonCancellable) { settleOwned() }
                        if (status != "complete" && status != "cancelled") break
                    } else update(index) { it.copy(status = "failed", error = error.toUiText(R.string.phone_file_not_sent)) }
                }
            }
        } catch (error: CancellationException) {
            withContext(NonCancellable) { settleOwned() }
        } finally {
            onFinished(selected)
            synchronized(lock) {
                state = state.copy(active = false, cancelling = false, files = state.files.map {
                    if (it.transferId == null && it.status in listOf("queued", "preparing", "waiting", "waiting_device")) it.copy(status = "cancelled") else it
                })
                worker = null
                publish(state)
            }
        }
    }

    companion object { const val MAX_FILES = 32 }
}
