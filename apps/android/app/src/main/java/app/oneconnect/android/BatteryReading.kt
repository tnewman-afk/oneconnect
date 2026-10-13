package app.oneconnect.android

/** Values from Android's BATTERY_STATUS_* constants; kept independent of the framework for tests. */
internal object BatteryChargeState {
    const val CHARGING = 2
    const val DISCHARGING = 3
    const val NOT_CHARGING = 4
    const val FULL = 5
}

/** An absent or invalid reading clears the previous value rather than reporting stale charge. */
internal fun batteryStatus(level: Int, scale: Int, status: Int, present: Boolean = true): BatteryStatus? {
    if (!present || scale <= 0 || level !in 0..scale) return null
    val charging = when (status) {
        BatteryChargeState.CHARGING -> true
        BatteryChargeState.DISCHARGING, BatteryChargeState.NOT_CHARGING, BatteryChargeState.FULL -> false
        else -> return null
    }
    return BatteryStatus((level.toLong() * 100 / scale).toInt(), charging)
}

internal fun Peer.visibleBattery(nowSeconds: Long = System.currentTimeMillis() / 1000): RemoteBattery? = battery?.takeIf {
    paired && online && it.level in 0..100 && it.updatedAt > 0 && nowSeconds - it.updatedAt in -10..120
}
