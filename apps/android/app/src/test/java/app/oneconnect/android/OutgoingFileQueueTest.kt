package app.oneconnect.android

import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.nio.file.Files
import kotlin.coroutines.CoroutineContext

class OutgoingFileQueueTest {
    private fun terminal(id: String, status: String = "complete", error: String? = null) =
        Transfer(id, "peer", "$id.bin", totalBytes = 3, direction = "send", status = status, error = error)
    private fun receipt(delivered: Int, failed: Int = 0, stopped: Int = 0) = UiText.Joined(listOfNotNull(
        uiText(R.string.batch_delivered, delivered),
        uiText(R.string.batch_failed, failed).takeIf { failed > 0 },
        uiText(R.string.batch_stopped_count, stopped).takeIf { stopped > 0 }))

    @Test(timeout = 6000) fun theNextFileWaitsForNativeCompletion() = runBlocking {
        val enteredWait = CompletableDeferred<Unit>()
        val firstResult = CompletableDeferred<Transfer>()
        val finished = CompletableDeferred<SendQueueState>()
        val dispatched = mutableListOf<String>()
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { file, progress, accepted -> dispatched += file; progress(FilePreparation(file, 3, 3)); accepted(file) },
            awaitTransfer = { id -> if (id == "first") { enteredWait.complete(Unit); firstResult.await() } else terminal(id) },
            cancelTransfer = { fail("No cancellation was requested") },
            publish = { if (!it.active) finished.complete(it) },
        )
        assertTrue(queue.submit("peer", "Laptop", listOf("first", "second")))
        withTimeout(2000) { enteredWait.await() }
        assertEquals(listOf("first"), dispatched)
        assertTrue(queue.active)
        assertFalse("Another batch cannot bypass the active queue", queue.submit("peer", "Laptop", listOf("third")))
        firstResult.complete(terminal("first"))
        val result = withTimeout(2000) { finished.await() }
        assertEquals(listOf("first", "second"), dispatched)
        assertEquals(receipt(delivered = 2), result.receipt())
        assertFalse(result.active)
    }

    @Test(timeout = 6000) fun aProviderErrorKeepsItsFailureAndContinues() = runBlocking {
        val finished = CompletableDeferred<SendQueueState>()
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { file, _, accepted -> if (file == "unreadable") error("This provider is unavailable.") else accepted(file) },
            awaitTransfer = { terminal(it) }, cancelTransfer = {},
            publish = { if (!it.active) finished.complete(it) },
        )
        queue.submit("peer", "Laptop", listOf("unreadable", "good"))
        val result = withTimeout(2000) { finished.await() }
        assertEquals(listOf("failed", "complete"), result.files.map { it.status })
        assertEquals(UiText.Raw("This provider is unavailable."), result.files.first().error)
        assertEquals(receipt(delivered = 1, failed = 1), result.receipt())
    }

    @Test(timeout = 6000) fun cancellingAfterDispatchKeepsOwnershipUntilTheNativeTerminalEvent() = runBlocking {
        val root = Files.createTempDirectory("oneconnect-queue-owned").toFile()
        val store = OutgoingFileStore()
        val source = File(File(root, "source").apply { mkdirs() }, "photo.jpg").apply { writeBytes(byteArrayOf(1, 2, 3)) }
        val dispatched = CompletableDeferred<Unit>()
        val finished = CompletableDeferred<SendQueueState>()
        val nativeCancellations = mutableListOf<String>()
        try {
            val queue = OutgoingFileQueue<String>(this,
                dispatch = { file, _, accepted ->
                    assertEquals("own-job", file)
                    store.accept(file, source)
                    accepted(file)
                    dispatched.complete(Unit)
                    // Cancellation can discard a returning JNI result, after ownership was recorded.
                    awaitCancellation()
                },
                awaitTransfer = { id -> terminal(id, "cancelled").also { store.completeFrom(listOf(it)) } },
                cancelTransfer = { id -> assertTrue(source.isFile); nativeCancellations += id },
                publish = { if (!it.active) finished.complete(it) },
            )
            queue.submit("peer", "Laptop", listOf("own-job", "not-submitted"))
            withTimeout(2000) { dispatched.await() }
            queue.cancel()
            val result = withTimeout(2000) { finished.await() }
            assertEquals(listOf("own-job"), nativeCancellations)
            assertEquals(listOf("cancelled", "cancelled"), result.files.map { it.status })
            assertFalse(source.exists())
            assertNull(result.files.last().transferId)
            assertEquals(receipt(delivered = 0, stopped = 2), result.receipt())
        } finally { root.deleteRecursively() }
    }

    @Test(timeout = 6000) fun offlineFilesWaitBeforeOpeningAndSendOnReconnect() = runBlocking {
        val states = kotlinx.coroutines.flow.MutableStateFlow(AppState(running = true, snapshot = Snapshot(peers = listOf(Peer("peer", "Laptop", paired = true)))))
        val waiting = CompletableDeferred<Unit>()
        val finished = CompletableDeferred<SendQueueState>()
        val sent = mutableListOf<String>()
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { file, progress, accepted ->
                awaitOutgoingCapacity(states, "peer", 2000) { progress(FilePreparation(file, status = it)); waiting.complete(Unit) }
                sent += file
                accepted(file)
            },
            awaitTransfer = { terminal(it) }, cancelTransfer = {},
            publish = { if (!it.active) finished.complete(it) },
        )
        queue.submit("peer", "Laptop", listOf("first", "second"))
        waiting.await()
        assertTrue(sent.isEmpty())
        states.value = states.value.copy(snapshot = states.value.snapshot.copy(peers = listOf(Peer("peer", "Laptop", paired = true, online = true))))
        val result = finished.await()
        assertEquals(listOf("first", "second"), sent)
        assertEquals(listOf("complete", "complete"), result.files.map { it.status })
    }

    @Test(timeout = 6000) fun expiryFailsEveryUnsentFileAndReleasesSelection() = runBlocking {
        val states = kotlinx.coroutines.flow.MutableStateFlow(AppState(running = true, snapshot = Snapshot(peers = listOf(Peer("peer", "Laptop", paired = true)))))
        val finished = CompletableDeferred<SendQueueState>()
        var released = emptyList<String>()
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { _, _, _ -> awaitOutgoingCapacity(states, "peer", 1) {} },
            awaitTransfer = { error("No dispatch") }, cancelTransfer = {},
            publish = { if (!it.active) finished.complete(it) }, onFinished = { released = it },
        )
        queue.submit("peer", "Laptop", listOf("first", "second"))
        val result = finished.await()
        assertEquals(listOf("failed", "failed"), result.files.map { it.status })
        assertTrue(result.files.all { it.error == uiText(R.string.phone_queue_expired) })
        assertEquals(listOf("first", "second"), released)
    }

    @Test(timeout = 6000) fun cancellationWhileOfflineReleasesSelectionWithoutSending() = runBlocking {
        val states = kotlinx.coroutines.flow.MutableStateFlow(AppState(running = true, snapshot = Snapshot(peers = listOf(Peer("peer", "Laptop", paired = true)))))
        val waiting = CompletableDeferred<Unit>()
        val finished = CompletableDeferred<SendQueueState>()
        var releases = 0
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { _, _, _ -> awaitOutgoingCapacity(states, "peer", 2000) { waiting.complete(Unit) }; error("Should not dispatch") },
            awaitTransfer = { error("No dispatch") }, cancelTransfer = {},
            publish = { if (!it.active) finished.complete(it) }, onFinished = { releases++ },
        )
        queue.submit("peer", "Laptop", listOf("first", "second"))
        waiting.await()
        queue.cancel()
        assertEquals(listOf("cancelled", "cancelled"), finished.await().files.map { it.status })
        assertEquals(1, releases)
    }

    @Test(timeout = 6000) fun unpairingStopsTheQueueBeforeOpeningFiles() = runBlocking {
        val states = kotlinx.coroutines.flow.MutableStateFlow(AppState(running = true, snapshot = Snapshot(peers = listOf(Peer("peer", "Laptop", paired = true)))))
        val waiting = CompletableDeferred<Unit>()
        val finished = CompletableDeferred<SendQueueState>()
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { _, _, _ -> awaitOutgoingCapacity(states, "peer", 2000) { waiting.complete(Unit) }; error("Should not dispatch") },
            awaitTransfer = { error("No dispatch") }, cancelTransfer = {},
            publish = { if (!it.active) finished.complete(it) },
        )
        queue.submit("peer", "Laptop", listOf("first", "second"))
        waiting.await()
        states.value = states.value.copy(snapshot = Snapshot())
        assertEquals(listOf("failed", "cancelled"), finished.await().files.map { it.status })
    }

    @Test(timeout = 6000) fun aNativeFailureStopsTheQueueWithAnHonestReceipt() = runBlocking {
        val finished = CompletableDeferred<SendQueueState>()
        val dispatched = mutableListOf<String>()
        val queue = OutgoingFileQueue<String>(this,
            dispatch = { file, _, accepted -> dispatched += file; accepted(file) },
            awaitTransfer = { terminal(it, "failed", "This device does not allow files.") }, cancelTransfer = {},
            publish = { if (!it.active) finished.complete(it) },
        )
        queue.submit("peer", "Laptop", listOf("first", "second"))
        val result = withTimeout(2000) { finished.await() }
        assertEquals(listOf("first"), dispatched)
        assertEquals(UiText.Raw("This device does not allow files."), result.files.first().error)
        assertEquals(receipt(delivered = 0, failed = 1, stopped = 1), result.receipt())
    }

    @Test fun cancellationBeforeTheWorkerRunsDoesNotOpenAnyFile() {
        val pending = ArrayDeque<Runnable>()
        val dispatcher = object : CoroutineDispatcher() { override fun dispatch(context: CoroutineContext, block: Runnable) { pending.addLast(block) } }
        val scope = CoroutineScope(SupervisorJob() + dispatcher)
        var result = SendQueueState()
        var dispatches = 0
        var releases = 0
        val queue = OutgoingFileQueue<String>(scope, dispatch = { _, _, _ -> dispatches++ }, awaitTransfer = { terminal(it) }, cancelTransfer = {}, publish = { result = it }, onFinished = { releases++ })
        try {
            queue.submit("peer", "Laptop", listOf("first", "second"))
            queue.cancel()
            while (pending.isNotEmpty()) pending.removeFirst().run()
            assertEquals(0, dispatches)
            assertEquals(1, releases)
            assertFalse(queue.active)
            assertEquals(listOf("cancelled", "cancelled"), result.files.map { it.status })
        } finally { scope.cancel() }
    }

    @Test fun capacityAccountsForExistingJobsAndTheTotalNativeLimit() {
        val peer = Peer("peer", "Laptop", paired = true, online = true)
        fun snapshot(outgoing: Int, incoming: Int = 0) = Snapshot(peers = listOf(peer), transfers =
            List(outgoing) { Transfer("send-$it", "peer", "file", direction = "send", status = "sending") } +
                List(incoming) { Transfer("receive-$it", "peer", "file", direction = "receive", status = "receiving") })
        assertTrue(hasOutgoingCapacity(snapshot(3), "peer"))
        assertFalse(hasOutgoingCapacity(snapshot(4), "peer"))
        assertTrue(hasOutgoingCapacity(snapshot(3, 12), "peer"))
        assertFalse(hasOutgoingCapacity(snapshot(3, 13), "peer"))
        val freed = snapshot(4).let { it.copy(transfers = it.transfers.mapIndexed { i, file -> if (i == 0) file.copy(status = "complete") else file }) }
        assertTrue(hasOutgoingCapacity(freed, "peer"))
    }
}
