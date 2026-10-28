# Development

The repository pins Rust 1.99.0 in `rust-toolchain.toml`, JavaScript packages in `apps/desktop/package-lock.json`, and Gradle dependencies in Android lock files. Gradle's wrapper distribution has a SHA-256 checksum. GitHub actions use full commit references.

## Desktop

Install Node 24 and Rust using the official installers. On Windows add the Visual Studio C++ build tools and WebView2. On Ubuntu 24.04:

```bash
sudo apt-get install build-essential libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev patchelf
npm ci --prefix apps/desktop
npm --prefix apps/desktop run native:dev
```

The preparation script builds `oneconnect-daemon` in release mode and copies it into Tauri's generated resources. The UI talks through a same-user named pipe or Unix socket. Windows state is under `%APPDATA%/org.oneconnect.app`; Linux uses the platform's application config directory. Incoming files use `Downloads/OneConnect`. Change the receive directory with daemon arguments when testing; there is no folder preference editor yet.

Build Windows with `npm --prefix apps/desktop run native:build -- --bundles nsis`. Build Linux with `--bundles deb,rpm,appimage`. Packages appear under the repository's `target/release/bundle/`. Build on the target OS; no Apple host is needed.

For browser-only layout work run `npm --prefix apps/desktop run dev`. No devices or transfers are simulated. Native clipboard access, file picking and pairing require the native host.

### Refreshing a development desktop

`npm run build` updates the frontend assets only. After changing native commands or permission names, rebuild the Tauri host as well as the daemon using `native:dev` or `native:build`. A raw `unknown variant` error listing only the original six grants means an older native host is still running. A service with an existing per-user identity continues independently of the window and can also remain older than the newly staged binary.

On Windows, the running resource daemon locks its executable under `target/debug/binaries` (or the corresponding release/isolated target directory). Confirm there are no active transfers, quit the desktop, and stop only the daemon at that exact development path before replacing its resources. Keep `org.oneconnect.app` and the Downloads folder intact to retain identity, pairings, grants and received files. Reopen the rebuilt app and verify its executable path, service path and an online peer; merely closing and reopening the window does not update the service. An isolated `CARGO_TARGET_DIR` avoids build-file locks, but using the same storage still attaches to the already-running daemon.

## Android

Set `JAVA_HOME` to JDK 21 and `ANDROID_HOME` to your SDK. Install SDK platform 36, build-tools 36.0.0 and NDK 28.2.13676358. The legacy SDK manager accepts `"platforms;android-36"`; newer Android CLI tools accept `android sdk install platforms/android-36`.

Windows:

```powershell
./scripts/build-android-native.ps1
./apps/android/gradlew.bat -p apps/android --no-daemon :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug :app:bundleRelease
```

Linux:

```bash
bash scripts/build-android-native.sh
chmod +x apps/android/gradlew
apps/android/gradlew -p apps/android --no-daemon :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug :app:bundleRelease
```

Native libraries have 16 KiB page alignment. The APK includes arm64-v8a and x86_64. Release AABs are unsigned; app-store publishing and private signing are later release work. Do not commit keystores, signing credentials or device identities.

## Automated checks

Rust tests use real loopback TLS peers and private temporary identities. They cover both-side pairing, encrypted transfers, corrupt files, replay rejection, persistence, revocation, fingerprint checks and same-user IPC. `cargo run -p oneconnect-cli -- smoke` provides a concise real-peer smoke check. Native desktop tests require the platform's Tauri dependencies.

Frontend tests use controlled fixtures to verify approval guards, unavailable/offline action gating, actual daemon status mapping and explicit clipboard access. Fixtures are test code only. Android JVM tests cover parsing and file/address handling. Instrumentation checks the real Compose UI and Keystore.

For Android ↔ desktop integration, use a **dedicated emulator or disposable test device**. The script installs debug/test APKs and clears only OneConnect's app data on that test device:

```powershell
cargo build --release -p oneconnect-daemon
node scripts/test-android-peer.mjs --adb /path/to/adb --serial emulator-5554 --disposable-device
```

The script spawns a fresh loopback daemon, forwards a single test port with `adb reverse`, compares codes reported independently by both endpoints, approves each only after they match, and verifies deterministic 256 KiB files and text in both directions. Android also receives a colliding filename: the generated sentinel must remain unchanged and the new file must have its own verified contents. The script deletes generated desktop identities/content and removes its reverse mapping when finished. Reports without message contents or comparison codes are under `.artifacts/android-integration/`. The production app has no exported test approval endpoint.

The GitHub workflow runs this test with Linux KVM. A Windows emulator requires a working local hypervisor; this repository does not change host security settings or install a driver automatically.

For a small Windows idle measurement, run `./scripts/benchmark-daemon.ps1 -DaemonPath ./apps/desktop/src-tauri/binaries/oneconnect-daemon.exe`. It uses a disposable identity and records 30 seconds of daemon working set and CPU with discovery enabled and no paired peers. This does not measure the paired-idle, UI, transfer or battery targets; see the report's scenario and limitations.

For a generated 64 MiB same-host transfer sample, build `cargo build --locked --release -p oneconnect-daemon` and run `node docs/benchmarks/loopback-transfer.mjs`. It creates two disposable loopback-only peers, compares independent pairing codes, transfers through TLS, verifies the destination hash, then removes only its own temporary identities/content. Reports are under `.artifacts/benchmarks/`; the recorded result is a local sample, not a LAN or comparative performance claim.

## Working agreements

The fixture IPC controller is verified with `node --test scripts/fixture-ipc.test.mjs`. It uses temporary test sockets and covers incomplete replies, frame limits and absolute timeouts without accessing an application identity.

Use `codex/` branches and keep feature status truthful. A UI button needs a real implementation or an explicit development state. New privileged capabilities need separate grants and revocation tests. Keep peer data out of arbitrary shell/filesystem commands. Test content must be generated; diagnostics must redact personal content. Measure performance on defined hardware before claiming a target is met.
