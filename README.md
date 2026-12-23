# OneConnect

Share files and control media across your devices.

OneConnect is a Windows, Linux and Android device hub built with a shared Rust engine, Tauri/React desktop apps and a native Kotlin/Compose Android app. Both apps include dark and light themes.

**Pre-release build.** Pair devices, send files and folders, share text and clipboard contents, and enable optional features such as media controls, notification sharing and remote input per device. Guest sharing is temporary and asks before each incoming file. Check the [release review](docs/RELEASE_READINESS.md) for verification results and remaining release gates.

![The desktop app with sample devices](docs/images/desktop.jpg)

![The Android app with sample devices, on an API 36 emulator](docs/images/android.png)

## First connection

1. Open OneConnect on both devices on a reachable network.
2. On your computer, choose **Add device**. On Android, choose **Add device → Scan code**. Scan the code and confirm the named device on the computer. Only approve a scan you initiated.
3. For nearby devices, manual addresses or Bluetooth, compare the full verification code and approve on both devices. Use **Other ways** for a numeric IP address and connection port.
4. Choose a paired device and send files, text or your current clipboard. Select up to 32 files and follow the queue in Transfers. Ordinary text stays in Inbox; clipboard messages replace the receiving clipboard. Enable Synced clipboard on both devices to share future copies (Android sends while open, or from any app with [Shizuku](docs/SHIZUKU.md)).
5. In device details, choose whether that device may send you files and photos or text and links. These choices also apply to clipboard shares and remain after restart.
6. To show your battery on another device, enable **Battery level** on desktop or **Share my battery** on Android. Battery sharing starts off for each paired device.

An existing Tailscale network can provide reachability through a manual address. OneConnect still verifies its own device identities. No account or hosted service is required for local connections.

File queues prepare one selection at a time. Keep OneConnect running for items still waiting in the picker queue. Paired transfers already handed to the engine can retry after disconnection. On Android, staged sends can also recover after the app process is killed. Stopping connections deliberately releases the staged copies. Cancelling a send leaves the original file untouched.

Pairing codes work once and expire after two minutes. Closing the code view cancels its unfinished pairing. QR scanning uses the camera only while the scanner is open; camera images stay on the phone. Physical screen-to-camera validation remains open.

Battery gauges use native readings and show charging or low-battery states. Offline, missing or expired readings stay hidden. This development revision uses protocol v5; update both devices together because earlier alpha builds cannot connect to it. [Validation](docs/VALIDATION.md) identifies the exact revisions tested and the remaining physical-device checks.

## Build and run

Desktop prerequisites: Rust **1.99.0**, Node **24**, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). Windows requires MSVC and WebView2; Linux requires WebKitGTK 4.1 and GTK 3.

```powershell
npm ci --prefix apps/desktop
npm --prefix apps/desktop run native:dev
```

The native command builds the Rust background service before starting the app. Closing the window leaves the service running. A browser preview (`npm --prefix apps/desktop run dev`) is for layout work and shows that the native app is required for connections.

Android prerequisites: JDK **21**, SDK **37**, build-tools **36.0.0**, NDK **28.2.13676358**. Android 10 or later; arm64 and x86_64.

```powershell
./scripts/build-android-native.ps1
./apps/android/gradlew.bat -p apps/android :app:assembleDebug
```

On Linux, use `bash scripts/build-android-native.sh` and `./apps/android/gradlew -p apps/android :app:assembleDebug`. Both native libraries must exist before packaging. See [development instructions](docs/DEVELOPMENT.md), [desktop details](apps/desktop/README.md) and [Android details](apps/android/README.md).

## Verification and builds

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --exclude oneconnect-desktop --all-targets -- -D warnings
cargo test --workspace --exclude oneconnect-desktop
cargo run -p oneconnect-cli -- smoke
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

[GitHub Actions](https://github.com/tnewman-afk/oneconnect/actions) checks Rust on Windows/Linux and builds Windows NSIS installers, Linux DEB/RPM/AppImage packages, Android debug APKs and unsigned release AABs. Android instrumentation exercises the interface, Keystore storage and a real desktop peer in an emulator. Development artifacts are retained for 14 days; they are not signed consumer releases.

## Project documents

- [Accepted implementation plan](docs/IMPLEMENTATION_PLAN.md) and [feature coverage](docs/FEATURES.md)
- [Architecture and protocol](docs/ARCHITECTURE.md)
- [Interface and motion](docs/DESIGN.md)
- [Security and current limits](SECURITY.md)
- [Competitor review and comparison tasks](docs/COMPETITORS.md)
- [Release review](docs/RELEASE_READINESS.md)
- [Shizuku on Android](docs/SHIZUKU.md)
- [Validation record](docs/VALIDATION.md)

Original implementation, licensed **GPL-3.0-only**. KDE Connect is a research and feature reference; this build does not speak KDE Connect's protocol. Apple platforms are outside the current target set. Dependency licenses remain with their respective authors.
