package app.oneconnect.android

import androidx.core.content.FileProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

@RunWith(AndroidJUnit4::class)
class ReceivedFilesTest {
    @Test fun providerSharesReceivedFilesAndRefusesPrivateState() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val received = File(context.filesDir, "received").apply { mkdirs() }
        val file = File(received, "provider-test.txt").apply { writeText("OneConnect provider fixture") }
        val privateFile = File(context.filesDir, "private-provider-fixture").apply { writeText("private fixture") }
        try {
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
            assertEquals("OneConnect provider fixture", context.contentResolver.openInputStream(uri)!!.bufferedReader().use { it.readText() })
            assertThrows(IllegalArgumentException::class.java) { FileProvider.getUriForFile(context, "${context.packageName}.files", privateFile) }
        } finally { file.delete(); privateFile.delete() }
    }
}
