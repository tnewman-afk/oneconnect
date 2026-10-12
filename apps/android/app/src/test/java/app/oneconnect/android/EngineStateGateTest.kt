package app.oneconnect.android

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.*
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

class EngineStateGateTest {
    @Test(timeout = 6000) fun anOlderPollCannotOverwriteANewerSharingChoice() = runBlocking {
        val gate = EngineStateGate()
        val nativeAllowed = AtomicBoolean(true)
        val shownAllowed = AtomicBoolean(true)
        val commitStarted = CompletableDeferred<Unit>()
        val actionStarted = CompletableDeferred<Unit>()
        val releaseCommit = CountDownLatch(1)
        val poll = async(Dispatchers.IO) {
            gate.readAndCommit(read = { nativeAllowed.get() }, commit = { snapshot ->
                commitStarted.complete(Unit)
                check(releaseCommit.await(3, TimeUnit.SECONDS))
                shownAllowed.set(snapshot)
            })
        }
        withTimeout(2000) { commitStarted.await() }
        val action = async(Dispatchers.IO) {
            actionStarted.complete(Unit)
            gate.transaction {
                nativeAllowed.set(false)
                shownAllowed.set(nativeAllowed.get())
            }
        }
        try {
            withTimeout(2000) { actionStarted.await() }
            // The old poll is paused between its read and visible state update.
            // Releasing the lock before that update lets this action finish too early.
            assertNull("A sharing command must wait until the older state is committed", withTimeoutOrNull(200) { action.await() })
        } finally {
            releaseCommit.countDown()
            withTimeout(2000) { poll.await(); action.await() }
        }
        assertFalse("The final UI must show the saved block", shownAllowed.get())
        assertEquals(nativeAllowed.get(), shownAllowed.get())
    }

    @Test(timeout = 6000) fun disconnectCannotBeUndoneByADelayedStartCommit() = runBlocking {
        val gate = EngineStateGate()
        val running = AtomicBoolean(false)
        val startCommitEntered = CompletableDeferred<Unit>()
        val stopStarted = CompletableDeferred<Unit>()
        val releaseStart = CountDownLatch(1)
        val start = async(Dispatchers.IO) {
            gate.readAndCommit(read = { true }, commit = { started ->
                startCommitEntered.complete(Unit)
                check(releaseStart.await(3, TimeUnit.SECONDS))
                running.set(started)
            })
        }
        withTimeout(2000) { startCommitEntered.await() }
        val stop = async(Dispatchers.IO) {
            stopStarted.complete(Unit)
            gate.transaction { running.set(false) }
        }
        try {
            withTimeout(2000) { stopStarted.await() }
            assertNull("Disconnect must serialize after the pending start state", withTimeoutOrNull(200) { stop.await() })
        } finally {
            releaseStart.countDown()
            withTimeout(2000) { start.await(); stop.await() }
        }
        assertFalse("A completed disconnect must stay disconnected", running.get())
    }
}
