<div align="center">

<img src="docs/images/banner.svg" width="100%" alt="OneConnect: files, clipboard, media and more, straight between your own devices.">

<br>

![Windows, Linux, Android](https://img.shields.io/badge/runs%20on-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-f3f4ef?style=flat-square&labelColor=1a1a18)
![Rust, Tauri, Kotlin](https://img.shields.io/badge/built%20with-Rust%20%C2%B7%20Tauri%20%C2%B7%20Kotlin-f3f4ef?style=flat-square&labelColor=1a1a18)
[![Checks](https://img.shields.io/github/actions/workflow/status/tnewman-afk/oneconnect/checks.yml?branch=main&style=flat-square&labelColor=1a1a18&label=checks)](../../actions/workflows/checks.yml)
[![GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-5bb974?style=flat-square&labelColor=1a1a18)](LICENSE)

**[What it does](#what-it-does)** · **[Get it](#get-it)** · **[Connect two devices](#connect-two-devices)** · **[Privacy](#private-by-design)** · **[How it works](#how-it-works)** · **[Build](#build)**

</div>

Your phone, your laptop and your desktop, working as one. OneConnect moves files, text and clipboard
between them, and lets one control what plays on another. It talks directly from device to device: no
account, no cloud, nothing in the middle.

<p align="center"><img src="docs/images/desktop.jpg" width="92%" alt="The desktop app: a phone's page with recent messages and files, battery, storage, what is playing and recent photos"></p>
<p align="center"><img src="docs/images/android.png" width="92%" alt="Three Android screens: the device list, a computer's page with its controls, and the activity between them"></p>
<p align="center"><sub>Both apps with sample devices.</sub></p>

> [!NOTE]
> **This is a pre-release.** It works and is heavily tested, but the Android app has only been tested
> on an emulator so far, and builds aren't signed for release. What was checked and what is still open
> is written down in the [release review](docs/RELEASE_READINESS.md).

## What it does

<table>
<tr>
<td width="33%" valign="top"><b>Send anything</b><br><br>Files, whole folders, text and links. Interrupted transfers resume, and files sent to an offline device wait for it.</td>
<td width="33%" valign="top"><b>One clipboard</b><br><br>Copy on one device, paste on another, text or images. Anything marked sensitive is skipped.</td>
<td width="33%" valign="top"><b>Media and volume</b><br><br>Play, pause, skip, seek and set the volume of whatever is playing on the other device.</td>
</tr>
<tr>
<td valign="top"><b>Notifications</b><br><br>See your phone's on the computer, reply, use their buttons or dismiss them. Mute any app.</td>
<td valign="top"><b>Touchpad and keyboard</b><br><br>Drive the computer from your phone, present slides with the volume keys, or type on the phone from the PC.</td>
<td valign="top"><b>Files and photos</b><br><br>Browse the folders you chose to share, and look through recent photos.</td>
</tr>
<tr>
<td valign="top"><b>Quick actions</b><br><br>Lock, sleep, mute, keep awake, ring a lost phone, or run your own saved commands.</td>
<td valign="top"><b>Wi-Fi, then Bluetooth</b><br><br>Bluetooth stands by and takes over when Wi-Fi drops. You can even pair with no network at all.</td>
<td valign="top"><b>Guests</b><br><br>Share with somebody else's device just once. Every incoming file asks first.</td>
</tr>
</table>

Also in there: device groups, battery and phone status, calls and messages on the PC, a drawing tablet
mode, one mouse and keyboard across two computers, and automations such as pausing music during a
call. The [feature ledger](docs/FEATURES.md) and the [plan](plan.md) list what each platform supports.

**Better with [Shizuku](docs/SHIZUKU.md).** It is optional. With it, Android setup takes one tap, the
clipboard is shared from any app, and the connection comes back by itself on phones that end apps you
swipe away.

## Get it

There is no signed release yet. You can:

- **Download a development build.** Open the latest green
  [Build apps](../../actions/workflows/builds.yml?query=branch%3Amain+is%3Asuccess) run and look under
  *Artifacts*: a Windows installer, Linux DEB, RPM and AppImage packages, and an Android APK. GitHub
  asks you to sign in, and keeps them for 14 days.
- **[Build it yourself](#build).**

Use the same version on both devices. Older alpha builds can't connect to this one.

## Connect two devices

1. Open OneConnect on both.
2. On the computer choose **Add device**. On the phone choose **Add device**, then **Scan code**.
3. Scan, and confirm the phone's name on the computer.

That's it. They reconnect by themselves from now on. No camera? Use nearby devices, an address or
Bluetooth, and check that both screens show the same code. The [guide](docs/GUIDE.md) covers those,
Tailscale, and what happens to waiting files.

## Private by design

- **You approve every device.** Codes work once and expire after two minutes.
- **You choose what each device may do.** Input, media control, commands, notifications and shared
  folders are separate switches for each device, and the engine enforces them, not the interface.
- **Everything travels over TLS 1.3**, between devices that recognise each other's certificate.
- **No command ever comes from the other side.** A device can only pick from actions you saved.
- **What is kept is sealed.** Activity is encrypted on disk and cleared after 7 days unless you change it.

More, including the current limits: [SECURITY.md](SECURITY.md).

## How it works

One Rust engine does the work on every platform. The apps are native shells around it.

```mermaid
flowchart LR
  subgraph PC["Windows and Linux"]
    D["Tauri + React app"] --> B["Background service"] --> R1["Rust engine"]
  end
  subgraph Phone["Android"]
    K["Kotlin + Compose app"] --> J["Foreground service"] --> R2["Rust engine"]
  end
  R1 <== "TLS 1.3 over Wi-Fi" ==> R2
  R1 <-. "Bluetooth, standing by" .-> R2
```

Closing the window doesn't end the connection, because the service runs on its own. Changes
are pushed as they happen, and an idle phone leaves the pinging to the computer. The whole
design is in [Architecture and protocol](docs/ARCHITECTURE.md).

## Build

**Desktop:** Rust **1.99.0**, Node **24** and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). Windows needs MSVC and WebView2;
Linux needs WebKitGTK 4.1 and GTK 3.

```powershell
npm ci --prefix apps/desktop
npm --prefix apps/desktop run native:dev
```

**Android 10 or later:** JDK **21**, SDK **37**, build-tools **36.0.0** and NDK **28.2.13676358**.

```powershell
./scripts/build-android-native.ps1
./apps/android/gradlew.bat -p apps/android :app:assembleDebug
```

On Linux use `bash scripts/build-android-native.sh` and
`./apps/android/gradlew -p apps/android :app:assembleDebug`. The native libraries have to be built first.

<details>
<summary><b>Tests and checks</b></summary>

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --exclude oneconnect-desktop --all-targets -- -D warnings
cargo test --workspace --exclude oneconnect-desktop
cargo run -p oneconnect-cli -- smoke
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

[GitHub Actions](../../actions) checks Rust on Windows and Linux, builds every package, and runs the
Android app against a real desktop peer in an emulator.

</details>

More in the [development instructions](docs/DEVELOPMENT.md), and the notes for the
[desktop](apps/desktop/README.md) and [Android](apps/android/README.md) apps.

## Documents

| Using it | Building it | Where it stands |
|---|---|---|
| [Guide](docs/GUIDE.md) | [Architecture](docs/ARCHITECTURE.md) | [Release review](docs/RELEASE_READINESS.md) |
| [Shizuku on Android](docs/SHIZUKU.md) | [Development](docs/DEVELOPMENT.md) | [Validation record](docs/VALIDATION.md) |
| [Security and limits](SECURITY.md) | [Interface and motion](docs/DESIGN.md) | [Feature ledger](docs/FEATURES.md) |
| | [Implementation plan](docs/IMPLEMENTATION_PLAN.md) | [Other apps compared](docs/COMPETITORS.md) |

## Licence

[GPL-3.0-only](LICENSE), and an original implementation. KDE Connect was a reference for research and
features; OneConnect doesn't speak its protocol. Dependencies keep their own licences.
