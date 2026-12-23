# Shizuku on Android

[Shizuku](https://shizuku.rikka.app/) lets an app the person approves use the rights of `adb shell`. OneConnect works without it. With it, setup takes one tap and some things Android keeps from ordinary apps become possible.

## What it does

| | Without Shizuku | With Shizuku |
| --- | --- | --- |
| Setup | Each permission by hand, with the right settings screen opened | **Set up everything** turns on what is selected |
| After an update or a cleaner app | Turn things on again | What was chosen is put back when connections start |
| Swiping the app away or force stopping it | Some phones end the connection until OneConnect is opened | The connection starts again in a few seconds |
| Shared clipboard, phone to PC | While OneConnect is open | From any app |
| Typing from a PC | Choose the OneConnect keyboard first | It switches by itself and gives your keyboard back after 20 seconds |
| Lock this phone, open links on it | Not offered | Per device, off by default |

Remote control is never included unless the person ticks it and reads what it allows.

## How it is built

- `ShizukuLink.kt`: whether Shizuku is missing, stopped, waiting for an answer, refused or ready, and the connection to the helper.
- `PhoneHelper.kt` with `IPhoneHelper.aidl`: a separate process running as Android's shell user. It offers a fixed list of jobs about OneConnect. There is no call that takes a command.
- `PhoneSetup.kt`: what can be set up, its real state, the helper's jobs for it and the settings screens to open by hand.
- `HelperFeatures.kt`: clipboard, lock, links and the borrowed keyboard.

## Staying connected

HyperOS and some others stop an app when it is swiped away, and Android then ignores everything the app scheduled for itself. The helper isn't part of the app's process, so it lives on. The app hands it a token; when the app's process dies, the helper is told at once (nothing polls) and starts `ConnectionService`. An app that keeps ending straight away is retried less and less often, up to every five minutes. Turning OneConnect off, or Settings › Stay connected when closed, ends this, and the helper ends with the app.

Tested on the emulator with the release build: back within two seconds of a force stop and five of a crash, and off after it was turned off. Connected and idle with the screen off, the helper used no measurable CPU and the app about 0.2 s a minute. A swipe on a real HyperOS phone is not confirmed yet. Shizuku itself must be running, so after a restart of the phone it has to be started again.

## Off

The OneConnect tile (Quick Settings, or Control Center on Xiaomi) and Settings › Turn off OneConnect turn everything off. `PowerOff.kt` stops the engine and service, lets go of the notification listener without losing its permission, disables the restart receiver and ends the process. The helper checks that the process is gone, then ends as well. With Shizuku the remote control accessibility service is turned off too and put back later; without it Android keeps that one service, and so the process, alive.

Android holds a tile for up to half a minute after a tap, so the process leaves after that. Ending it sooner makes Android start it again. The tile is an active tile: opening the panel starts nothing. After a restart of the phone Android briefly starts OneConnect for the listener and the tile; it sees that it is off and leaves. Opening the app no longer turns it on by itself.

Tested on the emulator with the release build: no process left 22 to 46 seconds after the tap, none after opening the panel or closing the app again, none a minute after a restart. On from the tile: connected in about a second.

## Phone makers

HyperOS and MIUI: the helper turns on Autostart (app op 10008) and sets the battery saver to No restrictions, then **reads both back**. If the phone doesn't confirm Autostart, the setup screen keeps the item open with a button to Xiaomi's own screen. ColorOS/OxygenOS/realme, vivo, Huawei/Honor and ASUS have no known command, so the item opens the maker's screen and the person confirms it.

**Not yet tried on a real HyperOS, ColorOS, vivo or Huawei phone.** The commands and screens come from public documentation of those systems. On an API 36 emulator with Shizuku running, setup, clipboard, keyboard and lock were tested in the debug and the minified release build, and opening links in the debug build.

## Trying it

`crates/core/examples/peer.rs` is a bare device that speaks the real protocol and touches nothing on the computer:

```
cargo run -p oneconnect-core --example peer -- target/peer 45610
```

Android shows "Shell pasted from your clipboard" when the helper reads a copy. That notice is Android's and stays on.
