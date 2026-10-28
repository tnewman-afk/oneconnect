// SPDX-License-Identifier: GPL-3.0-only
//! Operating-system notifications, so providers react to changes instead of
//! polling: clipboard updates, battery and power source changes, sleep and
//! resume, and network changes. Each watcher calls back on its own thread.
type Callback = Box<dyn Fn() + Send + Sync>;

/// What the platform could subscribe to. A false entry means its provider
/// keeps a slow fallback check instead.
#[derive(Debug, Default, Clone, Copy)]
pub struct Watching {
    pub clipboard: bool,
    pub battery: bool,
    pub network: bool,
    pub sleep: bool,
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{ffi::c_void, sync::OnceLock};
    use windows_sys::Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        NetworkManagement::IpHelper::{NotifyIpInterfaceChange, MIB_IPINTERFACE_ROW},
        Networking::WinSock::AF_UNSPEC,
        System::{
            DataExchange::AddClipboardFormatListener,
            LibraryLoader::GetModuleHandleW,
            Power::{
                PowerRegisterSuspendResumeNotification, PowerSettingRegisterNotification,
                DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PDEVICE_NOTIFY_CALLBACK_ROUTINE,
            },
            SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
            TranslateMessage, DEVICE_NOTIFY_CALLBACK, HWND_MESSAGE, MSG, PBT_APMRESUMEAUTOMATIC,
            PBT_APMSUSPEND, WM_CLIPBOARDUPDATE, WNDCLASSW,
        },
    };

    static CLIPBOARD: OnceLock<Callback> = OnceLock::new();
    static BATTERY: OnceLock<Callback> = OnceLock::new();
    static SUSPEND: OnceLock<Callback> = OnceLock::new();
    static RESUME: OnceLock<Callback> = OnceLock::new();
    static NETWORK: OnceLock<Callback> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }
    unsafe extern "system" fn window(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_CLIPBOARDUPDATE {
            if let Some(callback) = CLIPBOARD.get() {
                callback();
            }
            return 0;
        }
        DefWindowProcW(hwnd, message, w, l)
    }
    /// A message-only window receives WM_CLIPBOARDUPDATE for every copy.
    pub fn clipboard(callback: Callback) -> bool {
        if CLIPBOARD.set(callback).is_err() {
            return false;
        }
        let (ready, started) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let class = wide("OneConnectClipboardListener");
            let instance = GetModuleHandleW(std::ptr::null());
            let definition = WNDCLASSW {
                lpfnWndProc: Some(window),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&definition);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            let listening = !hwnd.is_null() && AddClipboardFormatListener(hwnd) != 0;
            let _ = ready.send(listening);
            if !listening {
                return;
            }
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        });
        started.recv().unwrap_or(false)
    }

    unsafe extern "system" fn power_setting(_: *const c_void, _: u32, _: *const c_void) -> u32 {
        if let Some(callback) = BATTERY.get() {
            callback();
        }
        0
    }
    unsafe extern "system" fn suspend_resume(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
        let callback = match kind {
            PBT_APMSUSPEND => SUSPEND.get(),
            PBT_APMRESUMEAUTOMATIC => RESUME.get(),
            _ => None,
        };
        if let Some(callback) = callback {
            callback();
        }
        0
    }
    /// Registrations live for the process, so their parameters do too.
    fn recipient(callback: PDEVICE_NOTIFY_CALLBACK_ROUTINE) -> HANDLE {
        Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: callback,
            Context: std::ptr::null_mut(),
        })) as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS as HANDLE
    }

    /// Battery percentage and AC/DC source changes, with no polling.
    pub fn battery(callback: Callback) -> bool {
        if BATTERY.set(callback).is_err() {
            return false;
        }
        let recipient = recipient(Some(power_setting));
        [GUID_BATTERY_PERCENTAGE_REMAINING, GUID_ACDC_POWER_SOURCE]
            .iter()
            .all(|guid| unsafe {
                let mut handle = std::ptr::null_mut();
                PowerSettingRegisterNotification(
                    guid,
                    DEVICE_NOTIFY_CALLBACK,
                    recipient,
                    &mut handle,
                ) == 0
            })
    }
    pub fn sleep(on_suspend: Callback, on_resume: Callback) -> bool {
        if SUSPEND.set(on_suspend).is_err() || RESUME.set(on_resume).is_err() {
            return false;
        }
        let mut handle = std::ptr::null_mut();
        unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                recipient(Some(suspend_resume)),
                &mut handle,
            ) == 0
        }
    }

    unsafe extern "system" fn interface_changed(
        _: *const c_void,
        _: *const MIB_IPINTERFACE_ROW,
        _: i32,
    ) {
        if let Some(callback) = NETWORK.get() {
            callback();
        }
    }
    pub fn network(callback: Callback) -> bool {
        if NETWORK.set(callback).is_err() {
            return false;
        }
        let mut handle: HANDLE = std::ptr::null_mut();
        unsafe {
            NotifyIpInterfaceChange(
                AF_UNSPEC,
                Some(interface_changed),
                std::ptr::null(),
                false,
                &mut handle,
            ) == 0
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;

    /// Read one netlink socket until it fails, calling back for each message.
    fn listen(protocol: i32, groups: u32, accept: fn(&[u8]) -> bool, callback: Callback) -> bool {
        let socket = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                protocol,
            )
        };
        if socket < 0 {
            return false;
        }
        let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        address.nl_family = libc::AF_NETLINK as u16;
        address.nl_groups = groups;
        let bound = unsafe {
            libc::bind(
                socket,
                (&address as *const libc::sockaddr_nl).cast(),
                std::mem::size_of::<libc::sockaddr_nl>() as u32,
            )
        };
        if bound != 0 {
            unsafe { libc::close(socket) };
            return false;
        }
        std::thread::spawn(move || {
            let mut buffer = vec![0u8; 8192];
            loop {
                let read =
                    unsafe { libc::recv(socket, buffer.as_mut_ptr().cast(), buffer.len(), 0) };
                if read <= 0 {
                    break;
                }
                if accept(&buffer[..read as usize]) {
                    callback();
                }
            }
            unsafe { libc::close(socket) };
        });
        true
    }
    pub fn clipboard(_: Callback) -> bool {
        // X11 XFixes and Wayland data-control need a display connection;
        // the provider checks the clipboard only while sharing is on.
        false
    }
    /// Kernel uevents for power_supply devices, as UPower uses.
    pub fn battery(callback: Callback) -> bool {
        listen(
            libc::NETLINK_KOBJECT_UEVENT,
            1,
            |message| {
                String::from_utf8_lossy(message)
                    .split('\0')
                    .any(|field| field == "SUBSYSTEM=power_supply")
            },
            callback,
        )
    }
    pub fn sleep(_: Callback, _: Callback) -> bool {
        // logind's PrepareForSleep needs D-Bus; peers notice within 15 s.
        false
    }
    pub fn network(callback: Callback) -> bool {
        listen(
            libc::NETLINK_ROUTE,
            (libc::RTMGRP_IPV4_IFADDR | libc::RTMGRP_IPV6_IFADDR | libc::RTMGRP_LINK) as u32,
            |_| true,
            callback,
        )
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;
    pub fn clipboard(_: Callback) -> bool {
        false
    }
    pub fn battery(_: Callback) -> bool {
        false
    }
    pub fn sleep(_: Callback, _: Callback) -> bool {
        false
    }
    pub fn network(_: Callback) -> bool {
        false
    }
}

pub fn watch_clipboard(callback: impl Fn() + Send + Sync + 'static) -> bool {
    platform::clipboard(Box::new(callback))
}
pub fn watch_battery(callback: impl Fn() + Send + Sync + 'static) -> bool {
    platform::battery(Box::new(callback))
}
pub fn watch_sleep(
    on_suspend: impl Fn() + Send + Sync + 'static,
    on_resume: impl Fn() + Send + Sync + 'static,
) -> bool {
    platform::sleep(Box::new(on_suspend), Box::new(on_resume))
}
pub fn watch_network(callback: impl Fn() + Send + Sync + 'static) -> bool {
    platform::network(Box::new(callback))
}

/// A burst of OS notifications becomes one call after it settles.
pub fn debounce(
    delay: std::time::Duration,
    action: impl Fn() + Send + 'static,
) -> impl Fn() + Send + Sync {
    let (sender, receiver) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        while receiver.recv().is_ok() {
            while receiver.recv_timeout(delay).is_ok() {}
            action();
        }
    });
    let sender = std::sync::Mutex::new(sender);
    move || {
        if let Ok(sender) = sender.lock() {
            let _ = sender.send(());
        }
    }
}

/// Password managers mark their copies; those are never shared. On Windows
/// the mark is the ExcludeClipboardContentFromMonitorProcessing format.
pub fn clipboard_is_sensitive() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::DataExchange::{
            IsClipboardFormatAvailable, RegisterClipboardFormatW,
        };
        let name: Vec<u16> = "ExcludeClipboardContentFromMonitorProcessing"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe {
            let format = RegisterClipboardFormatW(name.as_ptr());
            format != 0 && IsClipboardFormatAvailable(format) != 0
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}
