// SPDX-License-Identifier: GPL-3.0-only
//! Local power readings only. Sharing consent is enforced by the Rust engine.
use oneconnect_core::{BatteryStatus, Engine};
use std::{sync::Weak, time::Duration};

/// Power notifications deliver changes at once. A slow refresh remains
/// because the engine treats a reading older than 90 seconds as stale.
pub async fn monitor(engine: Weak<Engine>) {
    let changed = std::sync::Arc::new(tokio::sync::Notify::new());
    let signal = changed.clone();
    let watched = crate::system::watch_battery(move || signal.notify_one());
    let refresh = Duration::from_secs(if watched { 60 } else { 30 });
    loop {
        let Some(engine) = engine.upgrade() else {
            break;
        };
        let sample = tokio::task::spawn_blocking(read_system_battery)
            .await
            .unwrap_or(None);
        let _ = engine.update_local_battery(sample);
        drop(engine);
        tokio::select! {
            _ = changed.notified() => {}
            _ = tokio::time::sleep(refresh) => {}
        }
    }
}

pub fn read_system_battery() -> Option<BatteryStatus> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return None;
        }
        windows_reading(status.BatteryFlag, status.BatteryLifePercent)
    }
    #[cfg(target_os = "linux")]
    {
        read_linux_battery(std::path::Path::new("/sys/class/power_supply"))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

#[cfg(any(windows, test))]
fn windows_reading(flags: u8, percent: u8) -> Option<BatteryStatus> {
    // 128 means no system battery; 255 means the flags are unknown. The percent
    // is independently allowed to be 255 when Windows cannot obtain a level.
    if flags == 255 || flags & 128 != 0 || percent > 100 {
        return None;
    }
    Some(BatteryStatus {
        level: percent,
        charging: flags & 8 != 0,
    })
}

#[cfg(any(target_os = "linux", test))]
fn read_linux_battery(root: &std::path::Path) -> Option<BatteryStatus> {
    use std::{fs::File, io::Read};
    const MAX_SUPPLIES: usize = 32;
    fn text(path: &std::path::Path) -> Option<String> {
        let mut value = String::new();
        File::open(path)
            .ok()?
            .take(128)
            .read_to_string(&mut value)
            .ok()?;
        let value = value.trim();
        (value.len() <= 64).then(|| value.to_owned())
    }
    fn amount(path: &std::path::Path) -> Option<u64> {
        text(path)?.parse().ok()
    }
    fn energy(path: &std::path::Path) -> Option<(u64, u64)> {
        let current = amount(&path.join("energy_now"))?;
        let full = amount(&path.join("energy_full"))?;
        (full > 0 && current <= full).then_some((current, full))
    }
    fn ratio(current: u64, full: u64) -> Option<u8> {
        if full == 0 || current > full {
            return None;
        }
        Some(((u128::from(current) * 100 + u128::from(full) / 2) / u128::from(full)) as u8)
    }
    let entries = std::fs::read_dir(root)
        .ok()?
        .take(MAX_SUPPLIES + 1)
        .collect::<std::io::Result<Vec<_>>>()
        .ok()?;
    if entries.len() > MAX_SUPPLIES {
        return None;
    }
    let mut readings = Vec::new();
    for entry in entries {
        let path = entry.path();
        if text(&path.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        // Peripheral batteries (mice, controllers, etc.) are not the computer's
        // battery. Older drivers can omit scope for a system battery.
        match text(&path.join("scope")).as_deref() {
            Some("Device") => continue,
            Some("System") | None => {}
            _ => return None,
        }
        match text(&path.join("present")).as_deref() {
            Some("0") => continue,
            Some("1") | None => {}
            _ => return None,
        }
        let charging = match text(&path.join("status")).as_deref() {
            Some("Charging") => true,
            Some("Discharging" | "Full" | "Not charging") => false,
            _ => return None,
        };
        let energy = energy(&path);
        let level = if let Some(capacity) = text(&path.join("capacity")) {
            let level = capacity.parse::<u8>().ok()?;
            if level > 100 {
                return None;
            }
            level
        } else if let Some((current, full)) = energy {
            ratio(current, full)?
        } else {
            // Charge units are suitable for one battery's ratio, but cannot be
            // combined across packs with different voltages.
            ratio(
                amount(&path.join("charge_now"))?,
                amount(&path.join("charge_full"))?,
            )?
        };
        readings.push((level, charging, energy));
    }
    if readings.is_empty() {
        return None;
    }
    let level = if readings.iter().all(|reading| reading.2.is_some()) {
        let (current, full) = readings.iter().filter_map(|reading| reading.2).fold(
            (0_u128, 0_u128),
            |(current, full), (next, capacity)| {
                (current + u128::from(next), full + u128::from(capacity))
            },
        );
        ((current * 100 + full / 2) / full) as u8
    } else if readings.len() == 1 {
        readings[0].0
    } else {
        // Without comparable energy capacities a mean percentage would
        // misrepresent packs of different sizes. Leave the aggregate unknown.
        return None;
    };
    Some(BatteryStatus {
        level,
        charging: readings.iter().any(|reading| reading.1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    fn supply(root: &Path, name: &str, fields: &[(&str, &str)]) {
        let directory = root.join(name);
        std::fs::create_dir_all(&directory).unwrap();
        for (field, value) in fields {
            std::fs::write(directory.join(field), value).unwrap();
        }
    }
    #[test]
    fn windows_preserves_empty_full_and_charging_levels() {
        assert_eq!(
            windows_reading(0, 0),
            Some(BatteryStatus {
                level: 0,
                charging: false
            })
        );
        assert_eq!(
            windows_reading(8, 72),
            Some(BatteryStatus {
                level: 72,
                charging: true
            })
        );
        assert_eq!(
            windows_reading(1, 100),
            Some(BatteryStatus {
                level: 100,
                charging: false
            })
        );
    }
    #[test]
    fn windows_never_invents_a_level_for_missing_or_unknown_battery() {
        for (flags, level) in [(128, 100), (255, 50), (8, 255), (0, 101)] {
            assert!(windows_reading(flags, level).is_none());
        }
    }
    #[test]
    fn linux_excludes_peripherals_and_removed_batteries() {
        let root = tempfile::tempdir().unwrap();
        supply(
            root.path(),
            "mouse",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("capacity", "100"),
                ("status", "Full"),
            ],
        );
        supply(root.path(), "old", &[("type", "Battery"), ("present", "0")]);
        supply(
            root.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("scope", "System"),
                ("capacity", "24"),
                ("status", "Charging"),
            ],
        );
        assert_eq!(
            read_linux_battery(root.path()),
            Some(BatteryStatus {
                level: 24,
                charging: true
            })
        );
    }
    #[test]
    fn linux_combines_system_packs_by_energy_when_available() {
        let root = tempfile::tempdir().unwrap();
        supply(
            root.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("energy_now", "10"),
                ("energy_full", "20"),
                ("status", "Discharging"),
            ],
        );
        supply(
            root.path(),
            "BAT1",
            &[
                ("type", "Battery"),
                ("energy_now", "80"),
                ("energy_full", "80"),
                ("status", "Full"),
            ],
        );
        assert_eq!(
            read_linux_battery(root.path()),
            Some(BatteryStatus {
                level: 90,
                charging: false
            })
        );
    }
    #[test]
    fn linux_does_not_combine_incompatible_charge_units() {
        let root = tempfile::tempdir().unwrap();
        supply(
            root.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("charge_now", "5"),
                ("charge_full", "10"),
                ("status", "Discharging"),
            ],
        );
        supply(
            root.path(),
            "BAT1",
            &[
                ("type", "Battery"),
                ("charge_now", "4000"),
                ("charge_full", "4000"),
                ("status", "Not charging"),
            ],
        );
        assert!(read_linux_battery(root.path()).is_none());
        let single = tempfile::tempdir().unwrap();
        supply(
            single.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("charge_now", "5"),
                ("charge_full", "10"),
                ("status", "Discharging"),
            ],
        );
        assert_eq!(
            read_linux_battery(single.path()),
            Some(BatteryStatus {
                level: 50,
                charging: false
            })
        );
    }
    #[test]
    fn linux_invalid_or_partial_system_readings_clear_status() {
        for (field, value) in [
            ("capacity", "101"),
            ("capacity", "-1"),
            ("status", "Unknown"),
            ("present", "unknown"),
        ] {
            let root = tempfile::tempdir().unwrap();
            supply(
                root.path(),
                "BAT0",
                &[
                    ("type", "Battery"),
                    ("capacity", "50"),
                    ("status", "Discharging"),
                ],
            );
            std::fs::write(root.path().join("BAT0").join(field), value).unwrap();
            assert!(read_linux_battery(root.path()).is_none(), "{field}={value}");
        }
        let root = tempfile::tempdir().unwrap();
        supply(
            root.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "50"),
                ("status", "Discharging"),
            ],
        );
        supply(
            root.path(),
            "BAT1",
            &[("type", "Battery"), ("status", "Discharging")],
        );
        assert!(read_linux_battery(root.path()).is_none());
    }
    #[test]
    fn linux_has_no_fake_battery_and_bounds_supplier_scan() {
        let root = tempfile::tempdir().unwrap();
        assert!(read_linux_battery(root.path()).is_none());
        for index in 0..33 {
            supply(root.path(), &format!("supply{index}"), &[("type", "Mains")]);
        }
        assert!(read_linux_battery(root.path()).is_none());
    }
}
