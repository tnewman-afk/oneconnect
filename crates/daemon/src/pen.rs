// SPDX-License-Identifier: GPL-3.0-only
//! A tablet's pen on this PC (plan §14, Phase 4, 4.6). Pen samples arrive on
//! the `pen` channel, which needs this PC's `input` grant like the touchpad,
//! and become real pen input with pressure and tilt: a synthetic pen pointer
//! on Windows, a uinput tablet on Linux. Linux needs write access to
//! `/dev/uinput`, which the deb and rpm grant the active seat with a udev
//! rule; without it the tablet is told why. A stroke left open (the tablet
//! went away mid-line) is lifted after a short silence.
use serde_json::Value;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Pen near the surface, not touching.
    Hover,
    Down,
    Move,
    Up,
    /// Pen out of range.
    Leave,
}

/// One pen sample, already bounded: position and pressure 0–1, tilt in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub phase: Phase,
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
    pub tilt_x: i32,
    pub tilt_y: i32,
    pub barrel: bool,
    pub eraser: bool,
}

/// At most this many samples per message; more are dropped.
const MAX_SAMPLES: usize = 64;
/// A stroke still touching after this much silence is lifted.
const SILENCE: Duration = Duration::from_secs(2);

/// Samples from a `pen`/`events` message; anything malformed is skipped.
pub fn samples(body: &Value) -> Vec<Sample> {
    let unit = |v: &Value| {
        v.as_f64()
            .filter(|f| f.is_finite())
            .map(|f| f.clamp(0.0, 1.0))
    };
    let tilt = |v: &Value| {
        v.as_f64()
            .filter(|f| f.is_finite())
            .map_or(0, |f| f.clamp(-90.0, 90.0).round() as i32)
    };
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .take(MAX_SAMPLES)
                .filter_map(|e| {
                    let phase = match e["t"].as_str()? {
                        "hover" => Phase::Hover,
                        "down" => Phase::Down,
                        "move" => Phase::Move,
                        "up" => Phase::Up,
                        "leave" => Phase::Leave,
                        _ => return None,
                    };
                    Some(Sample {
                        phase,
                        x: unit(&e["x"])?,
                        y: unit(&e["y"])?,
                        pressure: unit(&e["p"]).unwrap_or(0.0),
                        tilt_x: tilt(&e["tx"]),
                        tilt_y: tilt(&e["ty"]),
                        barrel: e["b"].as_bool().unwrap_or(false),
                        eraser: e["e"].as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Where the pen is, so a lost stroke can be lifted in the same place.
struct State {
    device: Option<platform::Device>,
    touching: Option<Sample>,
    last: Instant,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Apply samples from an allowed device. The error is for the tablet to show.
pub fn apply(list: &[Sample]) -> Result<(), String> {
    let mut guard = STATE.lock().unwrap_or_else(|p| p.into_inner());
    let state = guard.get_or_insert_with(|| State {
        device: None,
        touching: None,
        last: Instant::now(),
    });
    if state.device.is_none() {
        state.device = Some(platform::Device::open()?);
    }
    let device = state.device.as_mut().expect("opened above");
    for sample in list {
        device.send(sample)?;
        state.touching = match sample.phase {
            Phase::Down | Phase::Move => Some(*sample),
            _ => None,
        };
    }
    state.last = Instant::now();
    Ok(())
}

/// Lift a stroke that has gone quiet; called from the channel loop.
pub fn tidy() {
    let mut guard = STATE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(state) = guard.as_mut() else { return };
    if let (Some(at), Some(device)) = (state.touching, state.device.as_mut()) {
        if state.last.elapsed() >= SILENCE {
            let _ = device.send(&Sample {
                phase: Phase::Up,
                ..at
            });
            let _ = device.send(&Sample {
                phase: Phase::Leave,
                ..at
            });
            state.touching = None;
        }
    }
}

/// This PC's screen size in pixels, so a tablet can shape its drawing area to match.
pub fn screen() -> Option<(u32, u32)> {
    platform::screen()
}

#[cfg(windows)]
mod platform {
    use super::{Phase, Sample};
    use windows_sys::Win32::{
        Foundation::POINT,
        UI::{
            Controls::{
                CreateSyntheticPointerDevice, DestroySyntheticPointerDevice,
                HSYNTHETICPOINTERDEVICE, POINTER_FEEDBACK_DEFAULT, POINTER_TYPE_INFO,
            },
            Input::Pointer::{
                InjectSyntheticPointerInput, POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT,
                POINTER_FLAG_INRANGE, POINTER_FLAG_PRIMARY, POINTER_FLAG_UP, POINTER_FLAG_UPDATE,
            },
            WindowsAndMessaging::{
                GetSystemMetrics, PEN_FLAG_BARREL, PEN_FLAG_ERASER, PEN_MASK_PRESSURE,
                PEN_MASK_TILT_X, PEN_MASK_TILT_Y, PT_PEN, SM_CXSCREEN, SM_CYSCREEN,
            },
        },
    };

    pub struct Device(HSYNTHETICPOINTERDEVICE);
    // The handle is only used under the pen state's lock.
    unsafe impl Send for Device {}

    impl Device {
        pub fn open() -> Result<Self, String> {
            // SAFETY: plain Win32 call; a null handle means the system refused.
            let handle =
                unsafe { CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_DEFAULT) };
            if handle.is_null() {
                return Err(
                    "This version of Windows can't take pen input from another device".into(),
                );
            }
            Ok(Self(handle))
        }

        pub fn send(&mut self, sample: &Sample) -> Result<(), String> {
            let (width, height) = super::screen().unwrap_or((1920, 1080));
            let flags = POINTER_FLAG_PRIMARY
                | match sample.phase {
                    Phase::Hover => POINTER_FLAG_INRANGE | POINTER_FLAG_UPDATE,
                    Phase::Down => {
                        POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_DOWN
                    }
                    Phase::Move => {
                        POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_UPDATE
                    }
                    Phase::Up => POINTER_FLAG_INRANGE | POINTER_FLAG_UP,
                    Phase::Leave => POINTER_FLAG_UPDATE,
                };
            // SAFETY: zeroed is a valid POINTER_TYPE_INFO; only the pen variant is written.
            let mut info: POINTER_TYPE_INFO = unsafe { std::mem::zeroed() };
            info.r#type = PT_PEN;
            // SAFETY: the union's pen variant is the one this type tag selects.
            let pen = unsafe { &mut info.Anonymous.penInfo };
            pen.pointerInfo.pointerType = PT_PEN;
            pen.pointerInfo.pointerFlags = flags;
            pen.pointerInfo.ptPixelLocation = POINT {
                x: (sample.x * f64::from(width.saturating_sub(1))).round() as i32,
                y: (sample.y * f64::from(height.saturating_sub(1))).round() as i32,
            };
            pen.penFlags = if sample.barrel { PEN_FLAG_BARREL } else { 0 }
                | if sample.eraser { PEN_FLAG_ERASER } else { 0 };
            pen.penMask = PEN_MASK_PRESSURE | PEN_MASK_TILT_X | PEN_MASK_TILT_Y;
            pen.pressure = if matches!(sample.phase, Phase::Down | Phase::Move) {
                (sample.pressure * 1024.0).round().clamp(1.0, 1024.0) as u32
            } else {
                0
            };
            pen.tiltX = sample.tilt_x;
            pen.tiltY = sample.tilt_y;
            // SAFETY: one valid entry, a live device handle.
            if unsafe { InjectSyntheticPointerInput(self.0, &info, 1) } == 0 {
                return Err("Windows didn't accept the pen input".into());
            }
            Ok(())
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateSyntheticPointerDevice.
            unsafe { DestroySyntheticPointerDevice(self.0) }
        }
    }

    pub fn screen() -> Option<(u32, u32)> {
        // SAFETY: plain Win32 calls.
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        (w > 0 && h > 0).then_some((w as u32, h as u32))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Phase, Sample};
    use std::{fs::File, io::Write, os::fd::AsRawFd};

    const EV_SYN: u16 = 0;
    const EV_KEY: u16 = 1;
    const EV_ABS: u16 = 3;
    const ABS_X: u16 = 0;
    const ABS_Y: u16 = 1;
    const ABS_PRESSURE: u16 = 0x18;
    const ABS_TILT_X: u16 = 0x1a;
    const ABS_TILT_Y: u16 = 0x1b;
    const BTN_TOOL_PEN: u16 = 0x140;
    const BTN_TOOL_RUBBER: u16 = 0x141;
    const BTN_TOUCH: u16 = 0x14a;
    const BTN_STYLUS: u16 = 0x14b;
    const INPUT_PROP_DIRECT: libc::c_ulong = 0x01;
    const BUS_VIRTUAL: u16 = 0x06;
    const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
    const UI_SET_ABSBIT: libc::c_ulong = 0x4004_5567;
    const UI_SET_PROPBIT: libc::c_ulong = 0x4004_556e;
    const UI_DEV_SETUP: libc::c_ulong = 0x405c_5503;
    const UI_ABS_SETUP: libc::c_ulong = 0x401c_5504;
    const UI_DEV_CREATE: libc::c_ulong = 0x5501;
    const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
    const RANGE: i32 = 32767;
    const PRESSURE: i32 = 4095;

    #[repr(C)]
    struct Setup {
        bustype: u16,
        vendor: u16,
        product: u16,
        version: u16,
        name: [u8; 80],
        ff_effects_max: u32,
    }
    #[repr(C)]
    struct AbsSetup {
        code: u16,
        _pad: u16,
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    pub struct Device {
        file: File,
        tool: Option<u16>,
    }

    fn ioctl(fd: i32, request: libc::c_ulong, arg: libc::c_ulong) -> Result<(), String> {
        // SAFETY: requests and arguments follow linux/uinput.h.
        if unsafe { libc::ioctl(fd, request as _, arg) } < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }

    impl Device {
        pub fn open() -> Result<Self, String> {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open("/dev/uinput")
                .map_err(|_| "This PC needs OneConnect's pen permission (/dev/uinput). Reinstall the OneConnect package or add its udev rule, then sign out and back in.".to_owned())?;
            let fd = file.as_raw_fd();
            ioctl(fd, UI_SET_EVBIT, EV_KEY.into())?;
            ioctl(fd, UI_SET_EVBIT, EV_ABS.into())?;
            ioctl(fd, UI_SET_EVBIT, EV_SYN.into())?;
            for key in [BTN_TOOL_PEN, BTN_TOOL_RUBBER, BTN_TOUCH, BTN_STYLUS] {
                ioctl(fd, UI_SET_KEYBIT, key.into())?;
            }
            ioctl(fd, UI_SET_PROPBIT, INPUT_PROP_DIRECT)?;
            for (code, minimum, maximum) in [
                (ABS_X, 0, RANGE),
                (ABS_Y, 0, RANGE),
                (ABS_PRESSURE, 0, PRESSURE),
                (ABS_TILT_X, -90, 90),
                (ABS_TILT_Y, -90, 90),
            ] {
                ioctl(fd, UI_SET_ABSBIT, code.into())?;
                let abs = AbsSetup {
                    code,
                    _pad: 0,
                    value: 0,
                    minimum,
                    maximum,
                    fuzz: 0,
                    flat: 0,
                    resolution: 0,
                };
                ioctl(fd, UI_ABS_SETUP, &abs as *const AbsSetup as libc::c_ulong)?;
            }
            let mut name = [0u8; 80];
            name[..15].copy_from_slice(b"OneConnect pen\0");
            let setup = Setup {
                bustype: BUS_VIRTUAL,
                vendor: 0x1d6b,
                product: 0x0104,
                version: 1,
                name,
                ff_effects_max: 0,
            };
            ioctl(fd, UI_DEV_SETUP, &setup as *const Setup as libc::c_ulong)?;
            ioctl(fd, UI_DEV_CREATE, 0)?;
            Ok(Self { file, tool: None })
        }

        fn event(buffer: &mut Vec<u8>, kind: u16, code: u16, value: i32) {
            // struct input_event: timeval (zero: the kernel stamps it), type, code, value.
            buffer.extend_from_slice(&[0u8; std::mem::size_of::<libc::timeval>()]);
            buffer.extend_from_slice(&kind.to_ne_bytes());
            buffer.extend_from_slice(&code.to_ne_bytes());
            buffer.extend_from_slice(&value.to_ne_bytes());
        }

        pub fn send(&mut self, sample: &Sample) -> Result<(), String> {
            let mut out = vec![];
            let tool = if sample.eraser {
                BTN_TOOL_RUBBER
            } else {
                BTN_TOOL_PEN
            };
            if self.tool.is_some_and(|t| t != tool) || sample.phase == Phase::Leave {
                if let Some(old) = self.tool.take() {
                    Self::event(&mut out, EV_KEY, old, 0);
                }
            }
            if sample.phase != Phase::Leave && self.tool.is_none() {
                Self::event(&mut out, EV_KEY, tool, 1);
                self.tool = Some(tool);
            }
            Self::event(
                &mut out,
                EV_ABS,
                ABS_X,
                (sample.x * f64::from(RANGE)).round() as i32,
            );
            Self::event(
                &mut out,
                EV_ABS,
                ABS_Y,
                (sample.y * f64::from(RANGE)).round() as i32,
            );
            let touching = matches!(sample.phase, Phase::Down | Phase::Move);
            let pressure = if touching {
                (sample.pressure * f64::from(PRESSURE)).round().max(1.0) as i32
            } else {
                0
            };
            Self::event(&mut out, EV_ABS, ABS_PRESSURE, pressure);
            Self::event(&mut out, EV_ABS, ABS_TILT_X, sample.tilt_x);
            Self::event(&mut out, EV_ABS, ABS_TILT_Y, sample.tilt_y);
            Self::event(&mut out, EV_KEY, BTN_STYLUS, i32::from(sample.barrel));
            match sample.phase {
                Phase::Down => Self::event(&mut out, EV_KEY, BTN_TOUCH, 1),
                Phase::Up | Phase::Leave => Self::event(&mut out, EV_KEY, BTN_TOUCH, 0),
                _ => {}
            }
            Self::event(&mut out, EV_SYN, 0, 0);
            self.file.write_all(&out).map_err(|e| e.to_string())
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            let _ = ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY, 0);
        }
    }

    /// The current X screen size; Wayland sessions without xrandr fall back to the tablet's own shape.
    pub fn screen() -> Option<(u32, u32)> {
        let output = std::process::Command::new("xrandr")
            .arg("--current")
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let current = text.split("current ").nth(1)?.split(',').next()?;
        let (w, h) = current.split_once(" x ")?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::Sample;
    pub struct Device;
    impl Device {
        pub fn open() -> Result<Self, String> {
            Err("Pen input isn't available on this system".into())
        }
        pub fn send(&mut self, _: &Sample) -> Result<(), String> {
            Ok(())
        }
    }
    pub fn screen() -> Option<(u32, u32)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn samples_are_bounded_and_malformed_ones_skipped() {
        let body = json!({ "events": [
            { "t": "down", "x": 0.5, "y": 0.25, "p": 0.8, "tx": 30, "ty": -12.4, "b": true },
            { "t": "move", "x": 1.7, "y": -3, "p": 9, "tx": 400, "ty": -400, "e": true },
            { "t": "fling", "x": 0.1, "y": 0.1 },
            { "t": "up", "x": "left", "y": 0.1 },
            { "t": "leave", "x": 0.4, "y": 0.4 },
        ] });
        let list = samples(&body);
        assert_eq!(list.len(), 3);
        assert_eq!(
            list[0],
            Sample {
                phase: Phase::Down,
                x: 0.5,
                y: 0.25,
                pressure: 0.8,
                tilt_x: 30,
                tilt_y: -12,
                barrel: true,
                eraser: false
            }
        );
        assert_eq!(
            (
                list[1].x,
                list[1].y,
                list[1].pressure,
                list[1].tilt_x,
                list[1].tilt_y,
                list[1].eraser
            ),
            (1.0, 0.0, 1.0, 90, -90, true)
        );
        assert_eq!(list[2].phase, Phase::Leave);
        let flood = json!({ "events": vec![json!({ "t": "move", "x": 0.1, "y": 0.1 }); 500] });
        assert_eq!(samples(&flood).len(), MAX_SAMPLES);
        assert!(samples(&json!({})).is_empty());
    }
}
