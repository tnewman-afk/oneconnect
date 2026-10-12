package app.oneconnect.android

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

@RunWith(AndroidJUnit4::class)
class IdentityVaultTest {
    @Test fun savedIdentityIsStableAndPrivateKeyIsNotStoredInPlaintext() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        DeviceIdentityVault.load(context).use { first ->
            DeviceIdentityVault.load(context).use { second ->
                assertArrayEquals(first.certificate, second.certificate)
                assertArrayEquals(first.privateKey, second.privateKey)
                val sealed = File(context.filesDir, "device-identity.sealed").readBytes()
                assertFalse("Persistent bytes must not contain the private signing key", sealed.asList().windowed(first.privateKey.size).any { it == first.privateKey.asList() })
                assertFalse(File(context.filesDir, "engine/identity.key").exists())
            }
        }
    }

    @Test fun legacyAtomicBackupRecoversTheSameIdentityAfterInterruptedWrite() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        DeviceIdentityVault.load(context).use { original ->
            val base = File(context.filesDir, "device-identity.sealed")
            val backup = File(base.path + ".bak")
            assertFalse(backup.exists())
            assertTrue(base.renameTo(backup))
            try {
                DeviceIdentityVault.load(context).use { recovered ->
                    assertArrayEquals(original.certificate, recovered.certificate)
                    assertArrayEquals(original.privateKey, recovered.privateKey)
                }
                assertTrue(base.exists())
                assertFalse(backup.exists())
            } finally {
                if (!base.exists() && backup.exists()) backup.renameTo(base)
            }
        }
    }

    @Test fun corruptExistingIdentityFailsClosedAndIsNotReplaced() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        DeviceIdentityVault.load(context).close()
        val base = File(context.filesDir, "device-identity.sealed")
        val original = base.readBytes()
        val damaged = original.copyOf().also { it[it.lastIndex] = (it.last().toInt() xor 1).toByte() }
        try {
            base.writeBytes(damaged)
            assertThrows(Exception::class.java) { DeviceIdentityVault.load(context).close() }
            assertArrayEquals(damaged, base.readBytes())
        } finally { base.writeBytes(original) }
    }
}
