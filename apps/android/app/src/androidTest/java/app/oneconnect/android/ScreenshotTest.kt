package app.oneconnect.android

import android.content.Context
import android.graphics.Bitmap
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** Captures the actual app, native service and discovery state; no invented device cards. */
@RunWith(AndroidJUnit4::class)
class ScreenshotTest {
    @Test fun captureActualMainScreenInDarkAndLightAppearance() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val preferences = context.getSharedPreferences("oneconnect", Context.MODE_PRIVATE)
        val hadPreference = preferences.contains("dark_theme")
        val original = preferences.getBoolean("dark_theme", true)
        val directory = File(context.filesDir, "test-screens").apply { mkdirs() }
        preferences.edit().putBoolean("dark_theme", true).commit()
        try {
            ActivityScenario.launch(MainActivity::class.java).use { activity ->
                val deadline = android.os.SystemClock.elapsedRealtime() + 30_000
                while (!ConnectionRepository.state.value.running && android.os.SystemClock.elapsedRealtime() < deadline) Thread.sleep(100)
                assertTrue("The real native connection service must be running", ConnectionRepository.state.value.running)
                instrumentation.waitForIdleSync()
                Thread.sleep(500)
                capture(File(directory, "android-main-dark.png"))
                preferences.edit().putBoolean("dark_theme", false).commit()
                activity.recreate()
                instrumentation.waitForIdleSync()
                Thread.sleep(500)
                capture(File(directory, "android-main-light.png"))
            }
        } finally {
            if (hadPreference) preferences.edit().putBoolean("dark_theme", original).commit() else preferences.edit().remove("dark_theme").commit()
        }
    }

    private fun capture(target: File) {
        val bitmap = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot()
        assertNotNull("Android must provide a screenshot of the visible app", bitmap)
        target.outputStream().use { assertTrue(bitmap!!.compress(Bitmap.CompressFormat.PNG, 100, it)) }
        bitmap!!.recycle()
        assertTrue(target.length() > 0)
    }
}
