// SPDX-License-Identifier: GPL-3.0-only
//! This computer's own name and type, used only as first-run defaults. A name
//! the user chose is stored by the engine and always wins.

/// The name other devices first see. Never "My computer": the Linux pretty
/// host name, or the Windows computer name unless Windows generated it.
pub fn friendly_name() -> String {
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok();
    let laptop = device_type() == "laptop";
    #[cfg(windows)]
    let host = std::env::var("COMPUTERNAME").ok();
    #[cfg(target_os = "linux")]
    let host = pretty_hostname(std::fs::read_to_string("/etc/machine-info").ok().as_deref())
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok());
    #[cfg(not(any(windows, target_os = "linux")))]
    let host: Option<String> = None;
    choose_name(host.as_deref(), user.as_deref(), laptop)
}

/// Laptops have a system battery or say so in their chassis type.
pub fn device_type() -> &'static str {
    if let Some(kind) = declared_chassis() {
        return kind;
    }
    if crate::battery::read_system_battery().is_some() {
        "laptop"
    } else {
        "desktop"
    }
}

#[cfg(target_os = "linux")]
fn declared_chassis() -> Option<&'static str> {
    std::fs::read_to_string("/sys/class/dmi/id/chassis_type")
        .ok()
        .and_then(|v| v.trim().parse::<u8>().ok())
        .and_then(chassis_type)
}
#[cfg(not(target_os = "linux"))]
fn declared_chassis() -> Option<&'static str> {
    None
}

#[cfg(any(target_os = "linux", test))]
fn chassis_type(code: u8) -> Option<&'static str> {
    // SMBIOS 3.x system enclosure types.
    match code {
        8 | 9 | 10 | 14 | 31 | 32 => Some("laptop"),
        30 => Some("tablet"),
        3..=7 | 13 | 15 | 16 | 35 | 36 => Some("desktop"),
        _ => None,
    }
}

#[cfg(any(target_os = "linux", test))]
fn pretty_hostname(machine_info: Option<&str>) -> Option<String> {
    machine_info?.lines().find_map(|line| {
        let value = line.strip_prefix("PRETTY_HOSTNAME=")?.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value)
            .replace("\\\"", "\"");
        (!value.trim().is_empty()).then_some(value)
    })
}

fn generated(host: &str) -> bool {
    // Windows setup names such as DESKTOP-4F2K9QA and LAPTOP-7HJ2LK3P.
    let upper = host.to_ascii_uppercase();
    ["DESKTOP-", "LAPTOP-", "WIN-"].iter().any(|prefix| {
        upper
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.len() >= 6 && rest.chars().all(|c| c.is_ascii_alphanumeric()))
    }) || ["localhost", "localhost.localdomain"].contains(&host)
}

fn choose_name(host: Option<&str>, user: Option<&str>, laptop: bool) -> String {
    let kind = if laptop { "laptop" } else { "PC" };
    let host = host.map(str::trim).filter(|h| !h.is_empty());
    let name = match host {
        Some(host) if !generated(host) => host.to_owned(),
        _ => match user.map(str::trim).filter(|u| !u.is_empty()) {
            Some(user) => {
                let mut chars = user.chars();
                let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
                format!("{}{}’s {kind}", first.unwrap_or_default(), chars.as_str())
            }
            None => format!("This {kind}"),
        },
    };
    oneconnect_core::validate_device_name(&name)
        .or_else(|_| {
            oneconnect_core::validate_device_name(
                &name
                    .chars()
                    .take(oneconnect_core::MAX_NAME_CHARS)
                    .collect::<String>(),
            )
        })
        .unwrap_or_else(|_| format!("This {kind}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_never_fall_back_to_a_generic_label_when_something_better_exists() {
        assert_eq!(choose_name(Some("Studio"), Some("sam"), false), "Studio");
        assert_eq!(
            choose_name(Some("DESKTOP-4F2K9QA"), Some("thomas"), false),
            "Thomas’s PC"
        );
        assert_eq!(
            choose_name(Some("LAPTOP-7HJ2LK3P"), Some("thomas"), true),
            "Thomas’s laptop"
        );
        assert_eq!(choose_name(Some("localhost"), None, true), "This laptop");
        assert_eq!(choose_name(None, None, false), "This PC");
        assert_eq!(
            choose_name(Some(&"x".repeat(90)), None, false)
                .chars()
                .count(),
            64
        );
    }

    #[test]
    fn linux_pretty_names_and_chassis_types_are_read() {
        assert_eq!(
            pretty_hostname(Some("CHASSIS=laptop\nPRETTY_HOSTNAME=\"Sam's ThinkPad\"\n"))
                .as_deref(),
            Some("Sam's ThinkPad")
        );
        assert_eq!(pretty_hostname(Some("PRETTY_HOSTNAME=\n")), None);
        assert_eq!(pretty_hostname(None), None);
        assert_eq!(chassis_type(10), Some("laptop"));
        assert_eq!(chassis_type(3), Some("desktop"));
        assert_eq!(chassis_type(1), None);
    }
}
