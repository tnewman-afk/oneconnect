package app.oneconnect.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PenSampleTest {
    @Test fun anUprightPenHasNoTiltAndALeaningOneTiltsTowardsItsDirection() {
        assertEquals(0 to 0, PenSample.tilt(0f, 0f))
        // Leaning 45 degrees, pointing right (orientation +90 degrees): all of it on x.
        val (x, y) = PenSample.tilt((Math.PI / 4).toFloat(), (Math.PI / 2).toFloat())
        assertEquals(45, x); assertEquals(0, y)
        // Pointing up the screen tilts away from the person on y.
        assertEquals(-45, PenSample.tilt((Math.PI / 4).toFloat(), 0f).second)
        // Extreme readings stay inside what PCs accept.
        val (fx, fy) = PenSample.tilt(10f, 1f)
        assert(fx in -90..90 && fy in -90..90)
    }

    @Test fun motionEventsMapToTheWireNames() {
        assertEquals("down", PenSample.phase(android.view.MotionEvent.ACTION_DOWN))
        assertEquals("up", PenSample.phase(android.view.MotionEvent.ACTION_CANCEL))
        assertEquals("leave", PenSample.phase(android.view.MotionEvent.ACTION_HOVER_EXIT))
        assertNull(PenSample.phase(android.view.MotionEvent.ACTION_POINTER_DOWN))
    }

    @Test fun samplesCarryOnlyTheButtonsInUse() {
        val json = PenSample("move", 0.5f, 0.25f, 0.8f, 10, -5, barrel = false, eraser = true).json()
        assertEquals("move", json["t"].toString().trim('"'))
        assertEquals(null, json["b"])
        assertEquals("true", json["e"].toString())
    }
}
