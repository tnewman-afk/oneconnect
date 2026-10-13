package app.oneconnect.android

import org.junit.Assert.*
import org.junit.Test

class BatteryReadingTest {
    @Test fun batteryUnitsAreScaledWithoutOverflow() {
        assertEquals(BatteryStatus(75, false), batteryStatus(150, 200, BatteryChargeState.DISCHARGING))
        assertEquals(BatteryStatus(33, true), batteryStatus(1, 3, BatteryChargeState.CHARGING))
        assertEquals(BatteryStatus(100, false), batteryStatus(Int.MAX_VALUE, Int.MAX_VALUE, BatteryChargeState.FULL))
        assertEquals(BatteryStatus(0, false), batteryStatus(0, 100, BatteryChargeState.NOT_CHARGING))
    }

    @Test fun invalidAndAbsentBatteryReadingsClearStatus() {
        assertNull(batteryStatus(-1, 100, BatteryChargeState.DISCHARGING))
        assertNull(batteryStatus(5, 0, BatteryChargeState.CHARGING))
        assertNull(batteryStatus(5, -1, BatteryChargeState.CHARGING))
        assertNull(batteryStatus(101, 100, BatteryChargeState.CHARGING))
        assertNull(batteryStatus(50, 100, BatteryChargeState.CHARGING, present = false))
    }

    @Test fun unknownChargeStateDoesNotReuseLastValidReading() {
        assertEquals(BatteryStatus(80, true), batteryStatus(80, 100, BatteryChargeState.CHARGING))
        assertNull(batteryStatus(80, 100, 1))
        assertNull(batteryStatus(80, 100, 99))
        assertEquals(BatteryStatus(79, false), batteryStatus(79, 100, BatteryChargeState.DISCHARGING))
    }

    @Test fun chargingMeansCurrentChargeNotMerelyPluggedOrFull() {
        assertTrue(batteryStatus(80, 100, BatteryChargeState.CHARGING)!!.charging)
        assertFalse(batteryStatus(100, 100, BatteryChargeState.FULL)!!.charging)
        assertFalse(batteryStatus(80, 100, BatteryChargeState.NOT_CHARGING)!!.charging)
        assertFalse(batteryStatus(80, 100, BatteryChargeState.DISCHARGING)!!.charging)
    }

    @Test fun batteryBadgeRequiresPairedOnlineValidReading() {
        val connected = Peer("pc", "Laptop", paired = true, online = true, battery = RemoteBattery(72, true, 123))
        assertEquals(RemoteBattery(72, true, 123), connected.visibleBattery(nowSeconds = 130))
        assertNull(connected.copy(online = false).visibleBattery(nowSeconds = 130))
        assertNull(connected.copy(paired = false).visibleBattery(nowSeconds = 130))
        assertNull(connected.copy(battery = RemoteBattery(101, false, 123)).visibleBattery(nowSeconds = 130))
        assertNull(connected.copy(battery = null).visibleBattery(nowSeconds = 130))
    }

    @Test fun oldOrInvalidClockReadingDoesNotStayOnScreen() {
        val connected = Peer("pc", "Laptop", paired = true, online = true, battery = RemoteBattery(72, true, 123))
        assertNotNull(connected.visibleBattery(nowSeconds = 243))
        assertNull(connected.visibleBattery(nowSeconds = 244))
        assertNotNull(connected.visibleBattery(nowSeconds = 113))
        assertNull(connected.visibleBattery(nowSeconds = 112))
        assertNull(connected.copy(battery = RemoteBattery(72, true, 0)).visibleBattery(nowSeconds = 130))
    }
}
