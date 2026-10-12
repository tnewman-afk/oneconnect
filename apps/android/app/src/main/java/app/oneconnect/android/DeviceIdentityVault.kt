package app.oneconnect.android

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Keystore protects the AES wrapping key; the TLS signing key is decrypted only in process memory. */
object DeviceIdentityVault {
    private const val ALIAS = "oneconnect.identity.v1"
    private const val MAGIC = 0x4F434931

    class Material(val certificate: ByteArray, val privateKey: ByteArray) : AutoCloseable {
        override fun close() { privateKey.fill(0) }
    }

    private fun wrappingKey(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true).setUserAuthenticationRequired(false).build())
        }.generateKey()
    }

    @Synchronized fun load(context: Context): Material {
        val file = AtomicFile(File(context.filesDir, "device-identity.sealed"))
        val key = wrappingKey()
        val legacyBackup = File(file.baseFile.path + ".bak")
        val pendingWrite = File(file.baseFile.path + ".new")
        // API 29 restores .bak in openRead; newer versions retain that legacy
        // recovery and use .new for pending writes. Never replace an existing identity.
        if (file.baseFile.exists() || legacyBackup.exists() || pendingWrite.exists()) {
            val encoded = file.openRead().use { input ->
                val buffer = ByteArray(8193)
                var length = 0
                while (length < buffer.size) {
                    val count = input.read(buffer, length, buffer.size - length)
                    if (count < 0) break
                    length += count
                }
                require(length <= 8192) { "Device identity is damaged." }
                buffer.copyOf(length)
            }
            DataInputStream(ByteArrayInputStream(encoded)).use { input ->
                require(input.readInt() == MAGIC) { "Device identity format is unsupported." }
                fun readBounded(limit: Int): ByteArray {
                    val size = input.readInt()
                    require(size in 1..limit) { "Device identity is damaged." }
                    return ByteArray(size).also { input.readFully(it) }
                }
                val certificate = readBounded(4096)
                val iv = readBounded(32)
                val ciphertext = readBounded(4096)
                require(input.available() == 0) { "Device identity is damaged." }
                val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv)); updateAAD(certificate) }
                return Material(certificate, cipher.doFinal(ciphertext))
            }
        }
        val generated = NativeBridge.generateIdentity()
        require(generated.size == 2) { "Could not create device identity." }
        val material = Material(generated[0], generated[1])
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key); updateAAD(material.certificate) }
            val ciphertext = cipher.doFinal(material.privateKey)
            val bytes = ByteArrayOutputStream().also { buffer ->
                DataOutputStream(buffer).use { output ->
                    output.writeInt(MAGIC)
                    listOf(material.certificate, cipher.iv, ciphertext).forEach { output.writeInt(it.size); output.write(it) }
                }
            }.toByteArray()
            val stream = file.startWrite()
            try { stream.write(bytes); file.finishWrite(stream) } catch (error: Throwable) { file.failWrite(stream); throw error }
            return material
        } catch (error: Throwable) { material.close(); throw error }
    }
}
