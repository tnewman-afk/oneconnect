# OneConnect for Android

Manual connections use an authenticated receipt to select the exact peer and pairing request. Incoming requests appear as named rows for explicit review. Connecting, waiting, connected and ended states never substitute another device's code. Close dismisses the flow; native work already underway can finish as an unapproved request. Disconnect and replacement service ownership invalidate pending replies before they can reopen the old flow.

Native Kotlin and Jetpack Compose interface backed by the same Rust engine as Windows and Linux. Android 10 (API 29) or later, arm64 and x86_64. The app compiles against and targets API 37. The local network permission flow is in LocalNetworkAccess.kt. See the [release review](../../docs/RELEASE_READINESS.md) for platform checks.

## Setup

The first start explains the app, then lists what this phone needs, with each item's real state. With [Shizuku](../../docs/SHIZUKU.md) one tap turns it all on; without it each item opens the right question or settings screen. OneConnect connects again after a restart or an update (Settings › Connections).

## What works

- Offline QR scanning of a Windows/Linux pairing invitation. Choose **Add a device → Scan a code** and explicitly allow the camera. Scanning checks the issuing identity before disclosing the claim; the device that showed the code then asks once, by name, whether to add the phone, with no code to compare. The code lasts two minutes and works once. Camera images stay on the phone; leaving the scanner releases camera use, and **Use an address** remains available. Real screen-to-camera checks are still required.

- Local discovery and manual IP/port connections, including an existing private network such as Tailscale.
- Nearby, manual and Bluetooth pairing require matching TLS-bound verification codes and approval on both devices. Forgetting a device removes trust.
- Encrypted file transfer with progress/cancellation and SHA-256 verification; select up to 32 files through Android's document picker without broad storage permission. The queue prepares and sends one file at a time.
- Share text, links, files and photos through Android's share menu. Explicit clipboard sends replace the receiving device’s clipboard. Opt-in clipboard sync sends new copies while OneConnect is open; received clipboard messages also apply while its connection service is running. Ordinary text remains in Inbox.
- A user-visible connected-device foreground service, with a Disconnect action. Android can stop it; reopening or tapping Connect starts it again.
- Neutral dark (default) and light appearance shared with the desktop app ([interface notes](../../docs/DESIGN.md)), and an animations switch.
- Per-device incoming controls for files/photos and text/links, including offline paired devices. Switches reflect saved engine settings; blocking incoming files stops unfinished receives.
- Live battery level and charging badges for paired, connected devices. **Share my battery** is a separate outgoing permission, off for every device until you enable it. Missing, invalid or expired readings display as unavailable rather than estimated values.

Selecting a device opens a full page with Device, Files, Photos, Media and Activity tabs. Back returns to all devices. Files and Photos browse an explicit shared library in either direction. Add up to 32 files at a time (200 shared copies per device), then enable Share my library for each paired device allowed to browse. Downloads use the existing verified transfer path; Android photo previews appear after downloading. This does not scan the whole phone gallery or expose arbitrary folders.

Media shows the PC's system player, including supported play, pause, previous, next and seek controls. Enable Media controls for this phone in the PC's device settings. Windows uses its system media-session API; Linux needs `playerctl` and an MPRIS-compatible player. Android publishes a remote MediaSession with notification and lock-screen controls; it does not play audio locally. Disconnected or stale sessions disappear.

Settings → Notifications and island controls media, transfers, live update requests, Xiaomi formatting, details and the PC used for media notifications. Active transfers show progress and cancel/stop actions. On Android 16+, finite transfers request promoted ongoing notifications; the OS and user notification settings decide promotion. The regular connection service notification is not promoted. Other island apps can read the standard media/progress notification if the user gives them access; OneConnect does not control those apps.

HyperOS notifications include Xiaomi's documented client-side island data, images and action bundles, with an ordinary Android notification fallback. Xiaomi requires registration, signing-certificate configuration and approval for each scenario before guaranteed island placement. Supply the registered app ID with `-PxiaomiAppId=...`; the manifest marks debug builds separately. Do not ship a made-up app ID. See [Xiaomi's setup](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2132), [client guide](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2131), and [Android live updates](https://developer.android.com/develop/ui/views/notifications/live-update).

Automatic background clipboard reads, notification mirroring, remote input and built-in relays remain unavailable. This revision uses protocol v5 / ALPN `oneconnect/5`; update both endpoints together.

Transfers shows queue preparation, current native progress and per-file results. Paired offline devices accept files from the document picker, share sheet and Direct Share. Unsent files wait for reconnection and expire seven days after selection. OneConnect retains SAF read grants where the provider permits it, then releases grants acquired for the selection when it ends; moved/deleted files or withdrawn provider access can still fail. Stop sending stops the current file and skips the remainder; cancelling one transfer skips that file. Local provider failures are reported and skipped; losing pairing, stopping connections or a dispatched native transfer failure stops the remainder. Waiting picker selections survive activity recreation within a live process. Paired files and folders already handed to the native engine use private staging under noBackupFilesDir. On startup the app reattaches live sources from the native send record and removes unreferenced copies. A killed process may resume those sends. Unprepared selections and guest sends cannot recover this way. Sharing permissions and other actions remain available during preparation. Disconnect releases owned staging only after the native engine acknowledges stopping.

The connection service owns the battery receiver. It registers only after its native engine starts, sends changes from Android's protected battery broadcasts, and refreshes the current system reading every 30 seconds while connected. Disconnecting or service destruction unregisters it; owner checks prevent an old service from updating a replacement engine. This uses no extra battery permission and does not wake the phone with alarms or a battery polling service. Android may delay work while asleep. Only the active charging state reports charging; a full battery has its own Full label. See [Android's battery constants](https://developer.android.com/reference/android/os/BatteryManager) and [context-registered receivers](https://developer.android.com/reference/android/content/Context#registerReceiver(android.content.BroadcastReceiver,%20android.content.IntentFilter)).

## Identity and storage

Android Keystore holds an AES-256-GCM wrapping key. The app persists an authenticated encrypted TLS private key in private storage; signing bytes are decrypted into process memory and passed over JNI, without a plaintext key file. Android Keystore may use hardware or software according to the device; OneConnect does not promise hardware-backed signing. App backup is disabled. Pairing records remain private app files.

Incoming files are stored in the app's private internal received folder, where the engine can publish verified files atomically without replacing an existing file. **Save or share** offers **Save a copy** through Android's document picker and **Share** through Android's share chooser. The newest 200 saved files remain accessible after restarting connections. Android document providers may not expose a filesystem path, so outgoing files are staged in a unique private-cache directory through a 64 KiB buffer, with free-space checks. Staging costs disk space up to the selected file's size; temporary files are deleted after an explicit transfer completion/cancellation event or engine stop. Activity cancellation after dispatch leaves the Rust-owned source intact. Cold process startup clears bounded generated UUID staging directories before starting the native engine, without recursing or following symlinks. Transfers interrupted by process termination need to be selected again.

## Build

Use JDK 21, Android SDK platform 37 (installed as `platforms;android-37.0`)/build-tools 36.0.0 and NDK 28.2.13676358. Gradle 8.13 distribution checksum, AGP 8.13.2, Kotlin 2.2.21 and Compose BOM 2025.12.01 are pinned. Run the repository Android build script to compile `oneconnect-android-ffi` for aarch64-linux-android and x86_64-linux-android and put `liboneconnect_android.so` into `app/src/main/jniLibs/<ABI>/` before assembling the app. Native libraries use 16 KiB ELF page alignment, and modern uncompressed packaging.

From this directory:

```powershell
.\gradlew.bat :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug :app:bundleRelease
```

Linux uses `./gradlew`. Release AABs are unsigned; supply private signing credentials through release infrastructure, never commit them.

## Real-device integration test

The automated emulator controller also reads a generated QR matrix from a private fixture file, decodes it with the production offline decoder and connects through the production invitation repository. It checks the exact issuer match, session and unapproved state before comparing codes. Payloads stay out of process arguments and reports. Its default `10.0.2.2` host alias is specific to Android Emulator. For an explicitly selected disposable physical device, pass `--invitation-endpoint DESKTOP_IPV4:45454` to the controller; the fixture then binds that host interface. Actual camera scanning remains a separate manual acceptance check.

`app.oneconnect.android.NativeIntegrationTest#localPeerRoundTrip` runs only with a `peerAddress` instrumentation argument. It starts the real Rust engine, connects to a real desktop peer, logs a comparison code, and waits for the operator to verify both devices. The debug test's approval file is consumed only by instrumentation; the production app exposes no automation receiver.

```powershell
adb shell am instrument -w -e class app.oneconnect.android.NativeIntegrationTest#localPeerRoundTrip -e peerAddress 192.168.1.5:45454 -e bidirectional true app.oneconnect.android.test/androidx.test.runner.AndroidJUnitRunner
```

Read `ONECONNECT_PAIRING` from logcat. Compare its code with the desktop engine's pairing request. Only after it matches, approve desktop and write that exact code into the test app's private `files/test-approved-code` with `adb shell run-as app.oneconnect.android`. The test approves Android and starts its actual system battery observer. In bidirectional mode, verify that the desktop has no battery reading, write `allow` to private `files/test-battery-grant`, and verify that the received battery matches `ONECONNECT_BATTERY_SHARED`. Then write `block` to that marker and verify withdrawal. Each battery step waits up to 60 seconds. The test next sends deterministic text and two 256 KiB generated files through the real SAF queue, and waits for the desktop to send back a file and text when `bidirectional=true`. It writes `files/integration-result.json` containing consent results, statuses, sizes and hashes without message contents. In bidirectional mode, independently verify both desktop files and the Android result, then write `complete` to private `files/test-controller-complete` within 60 seconds to permit teardown. Pairing waits up to 3 minutes; transfers wait up to 2 minutes. The repository's `scripts/test-android-peer.mjs` controller performs these comparisons, opt-in/withdrawal, both-file hash checks and the completion handoff on an explicitly selected disposable device.

`InterfaceTest` separately verifies that pairing never approves itself and an empty device list reports zero connected devices. `IdentityVaultTest` verifies identity stability across reloads and that stored bytes do not include the plaintext signing key. JVM tests cover snapshot defaults, file-name sanitation, manual address validation and transfer state cleanup. Gradle refuses to package the app when either native architecture is missing; committed dependency locks keep resolved libraries reproducible.

`InterfaceTest` also verifies offline device sharing controls, exact permission commands and confirmed snapshot state. Bidirectional native instrumentation creates a generated collision sentinel using CREATE_NEW, then checks it remains intact while the received copy has a distinct name and the correct hash.

`ScreenshotTest` launches the actual MainActivity and native service and captures dark/light appearance into private `files/test-screens/android-main-dark.png` and `android-main-light.png`. Run `adb shell am instrument -w -e class app.oneconnect.android.ScreenshotTest app.oneconnect.android.test/androidx.test.runner.AndroidJUnitRunner` on a disposable emulator, then retrieve those files with `adb exec-out run-as app.oneconnect.android cat files/test-screens/<name>`. The screenshots show real discovery state, without invented peers. [AtomicFile's API 29 implementation](https://android.googlesource.com/platform/frameworks/base/+/android-10.0.0_r1/core/java/android/util/AtomicFile.java) and [current implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/core/java/android/util/AtomicFile.java) explain the identity vault's legacy backup recovery.

References: [foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types), [Android Keystore](https://developer.android.com/privacy-and-security/keystore), [storage access framework](https://developer.android.com/training/data-storage/shared/documents-files), [16 KiB page sizes](https://developer.android.com/guide/practices/page-sizes), [AGP compatibility](https://developer.android.com/build/releases/agp-8-13-0-release-notes).
