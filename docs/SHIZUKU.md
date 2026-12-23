# Shizuku on Android

[Shizuku](https://shizuku.rikka.app/) lets an app the person approves use the rights of `adb shell`. OneConnect works without it. With it, setup takes one tap and some things Android keeps from ordinary apps become possible.

## What it does

| | Without Shizuku | With Shizuku |
| --- | --- | --- |
| Setup | Each permission by hand, with the right settings screen opened | **Set up everything** turns on what is selected |
| After an update or a cleaner app | Turn things on again | What was chosen is put back when connections start |
| Shared clipboard, phone to PC | While OneConnect is open | From any app |
| Typing from a PC | Choose the OneConnect keyboard first | It switches by itself and gives your keyboard back after 20 seconds |
| Lock this phone, open links on it | Not offered | Per device, off by default |

Remote control is never included unless the person ticks it and reads what it allows.

## How it is built

- `ShizukuLink.kt`: whether Shizuku is missing, stopped, waiting for an answer, refused or ready, and the connection to the helper.
- `PhoneHelper.kt` with `IPhoneHelper.aidl`: a separate process running as Android's shell user. It offers a fixed list of jobs about OneConnect. There is no call that takes a command.
- `PhoneSetup.kt`: what can be set up, its real state, the helper's jobs for it and the settings screens to open by hand.
- `HelperFeatures.kt`: clipboard, lock, links and the borrowed keyboard.

## Phone makers

HyperOS and MIUI: the helper turns on Autostart (app op 10008) and sets the battery saver to No restrictions, then **reads both back**. If the phone doesn't confirm Autostart, the setup screen keeps the item open with a button to Xiaomi's own screen. ColorOS/OxygenOS/realme, vivo, Huawei/Honor and ASUS have no known command, so the item opens the maker's screen and the person confirms it.

**Not yet tried on a real HyperOS, ColorOS, vivo or Huawei phone.** The commands and screens come from public documentation of those systems. On an API 36 emulator with Shizuku running, setup, clipboard, keyboard and lock were tested in the debug and the minified release build, and opening links in the debug build.

## Trying it

`crates/core/examples/peer.rs` is a bare device that speaks the real protocol and touches nothing on the computer:

```
cargo run -p oneconnect-core --example peer -- target/peer 45610
```

Android shows "Shell pasted from your clipboard" when the helper reads a copy. That notice is Android's and stays on.
