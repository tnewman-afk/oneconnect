# Handoff: redesign Phase 2

For the next agent picking up this work. Read this first, then `plan.md` → "Phase 2 progress" (§14).

## Where things stand

- Branch `codex/redesign-plan`, not pushed. Phase 2 commits: `7dcba54` (shared tokens/strings, desktop shell, host), `be1e091` (Android navigation and integrations), `eb2cc7e` (ask before receiving, send later for text, lasting Activity), `870e7ef` (Send to, Android 17 local network, Android checks/unread/privacy), `dd129a8` (Show my code), `5c80f62` (global shortcut), `a25157a` (docs), `762fac6` and `4aa2957` (scanner and Media strings), `0f66241` (send later for files), `ed3a137` (Android text outside composition onto shared strings), then the commit that finished Phase 2's implementation items (see below).
- Every Phase 2 implementation item is done. The **gate** is not: step counts by observation, a usability round, manual screen-reader/keyboard passes, and runs on physical devices and an emulator. Nothing has been verified on a device, an emulator or with users.

## What the last Phase 2 commit added

- **One-tap add after a QR scan** (both platforms). `PairingRequest.fromCode` marks requests made from a scanned code. The scanner approves its own side in `connect_invitation` once the issuer acknowledges the secret over the identity pinned in the code; the device that showed the code asks "Add Pixel 9 (Android phone)? Not now / Add". Tests: `invitation_tests.rs` (only the scanner consents; revoking or replacing the code before the showing device answers ends it), `connection.test.tsx`, `InterfaceTest.aScannedCodeAsksOnceByNameWithoutAComparison`. The plan asks for a security review of this before release.
- **Desktop notification clicks and buttons** (`src-tauri/src/notify.rs`). Clicks open the device or pairing request via the existing `oneconnect://` navigation; file offers get Accept/Decline, links Open link. Windows uses `tauri-winrt-notification`'s in-process `on_activated`; Linux uses `notify-rust` D-Bus actions on a thread per notification. A click after OneConnect quit only launches it (no COM activator).
- **No tray host** (GNOME without AppIndicator): `host::tray_host_available` checks for `org.kde.StatusNotifierWatcher`; closing the window then shows a one-time "still running" notification, and Settings › About shows Quit (`quit_app` command, `allow-quit` permission).
- **File managers**: Nemo action, Thunar Send To entry and a Nautilus Python extension in `src-tauri/linux/`, installed by the deb and rpm bundles next to the Dolphin menu.
- **Linux Secret Service** (`crates/core/src/keyring.rs`): `identity.key` is sealed with ChaCha20-Poly1305 under a random key kept in the Secret Service; plain keys migrate on start; no Secret Service keeps the private file.
- **Android**: Pause connections Quick Settings tile (`PauseTileService` in `DeviceShortcuts.kt`; resuming opens the app with `MainActivity.RESUME`), target/compile SDK 37 (CI installs `platforms;android-37.0`), every Kotlin file checked for hard-coded text.
- **Automated WCAG checks**: `apps/desktop/src/accessibility.test.tsx` runs axe-core over the five main screens.

## What the gate commit added

- **Step counts** (plan §3.2) through the real screens: `apps/desktop/src/step-counts.test.tsx` and `GateTest` on Android. Desktop: clipboard 1, files 1 + picker (0 by drop), link 2 + paste, open a received file 1, pair by scan 2, let the phone browse 3 + picker (device settings now has Add files beside "Browse your shared files"). Android: clipboard 1, files 1 + picker, link 2 + paste, open a received file 2 in the app (1 from the notification), add a PC by scanning 2.
- **Android accessibility checks**: `GateTest` runs the Accessibility Test Framework (`ui-test-junit4-accessibility`) on Devices, a device, its settings, Activity, Settings and the Add device sheet, at phone and tablet width. It found two real problems, now fixed: the Add device button had no accessible name (Material's `expanded` ExtendedFloatingActionButton clears its label's semantics), and the bottom sheet's drag handle was a 32 dp target.
- **NavigationSuiteScaffold** now picks the bar or rail by window size, with Add device in the rail header. `ListDetailPaneScaffold` was tried and not kept: with it, taps in a device's Activity were lost in about half the runs after scrolling (0 of 8 with the hand-built split), and the Back key needed two presses. The hand-built list-detail split stays.
- **Linux desktop build fixed**: `tauri-plugin-deep-link` 2.6.2 does not compile against `rust-ini` 0.21.3, so the desktop app had not built on Linux since deep links were added. `Cargo.lock` pins `rust-ini` 0.21.1 until the plugin can be updated.
- **Verified on Linux (WSL Ubuntu 26.04)**: workspace fmt, clippy `-D warnings` and tests; the desktop host builds, its tests pass and clippy is clean; `desktop-file-validate` passes the Thunar entry. The Secret Service test (`ONECONNECT_KEYRING_TEST=1 dbus-run-session -- …` with gnome-keyring unlocked) seals a new key, migrates a plain one and reloads both.
- **Verified on an emulator**: `node scripts/test-android-ui.mjs` passes all 22 tests on an API 36 Pixel 6 emulator; the layout and accessibility tests also pass at 1280 dp wide. Stale `InterfaceTest` expectations from Ask before receiving (files are three chips now) were updated.

## Not done, on purpose or for lack of a device

- People: the usability round (6–8 participants, SUS ≥ 80), observed step counts and timings, and manual TalkBack, NVDA, Narrator and Orca passes. None of this can be automated.
- The API 37 emulator image crash-loops on this machine (surfaceflinger aborts in every GPU mode), so the Android 17 local-network prompt, Tailscale ranges under it and the Pause tile still need an Android 17 device or a working image. Windows toast clicks and Linux notification buttons were built and tested in code, not clicked by hand; a desktop GNOME/KDE session is still needed for them and the no-tray notice.

## Phase 3

See `plan.md` → "Phase 3 progress"; every Phase 3 feature is built. Two engine paths carry them:

- **Actions** (`crates/core/src/actions.rs`): things one device asks another to do (Ring, Lock, Keep awake, Open on device). PC side `crates/daemon/src/actions.rs`, phone side `Ringer.kt`.
- **Channels** (`crates/core/src/channel.rs`): features whose payloads only the platforms understand (volume, calls, notifications, input, quick actions, folders, photos, clipboard images). PC side `crates/daemon/src/channels.rs` (+ `clipboard.rs` for images), phone side `PhoneListener.kt` (notifications, media), `PhoneShare.kt` (volume, calls, photos, requests), `PcControls.kt` and `RemoteInput.kt` (the phone's screens for a PC). A new channel needs: an entry in `CHANNELS` with its grant, the name in the daemon and Android `extra_features`, and `<grant>.share` on the device that owns the thing so the other side offers it. Anything that acts on a device must check `granted` and `channel_allowed` again.

Left for a device pass (see `docs/VALIDATION.md`): notification access, media sessions, photo permission, call pausing, `SendInput`/`xdotool` input and the widget on real hardware. PC → phone notifications and phone-side shared folders are not built.

CI follow-up (PR #2 was merged before its last CI run finished): the "Android UI and encrypted desktop integration" job had failed on this branch since Phase 1. Fixed in the merge: the emulator setup (phone-sized device, unlocked user, hidden ANR dialogs), the native integration test's stale expectations (scan consent, sent messages in Activity) and the report checker's test count (25). Locally the UI suite passes 25/25 and the desktop round trip 3/3, but confirm the job is green on `main`'s next run and fix anything left.

## How to work in this repo (learned the hard way)

- Shared text and colours: edit `packages/strings/en.json` / `packages/design-tokens/tokens.json`, then run `node scripts/generate-shared.mjs`. No `=0` plural branches (Android can't express them). Desktop TSX must use `t()`. On Android every Kotlin file is checked: composables use `stringResource`, other code returns `UiText` (`UiText.kt`) or resolves resources; mark a deliberate literal `// not interface text`. Host Rust strings come from keys under `notify.`, `tray.` and a few others (`HOST_PREFIXES`).
- Android Gradle needs JDK 21: `JAVA_HOME="/c/Program Files/Microsoft/jdk-21.0.12.101-hotspot" ANDROID_HOME="$LOCALAPPDATA/Android/Sdk" ./gradlew.bat :app:testDebugUnitTest :app:compileDebugAndroidTestKotlin :app:lintDebug --offline`. `assembleDebug` needs native libs that aren't built locally. Lint rejects `LocalContext.current.getString` in composables; hoist `stringResource` instead.
- Long inline Python heredocs in the Bash tool sometimes fail to parse; write edit scripts to the scratchpad and run them by path.
- The desktop host (`apps/desktop/src-tauri`) is excluded from CI clippy but included in `cargo fmt --check`; `src/strings.rs` is generated and marked `#[rustfmt::skip]`. If a dev build of the app is running, its daemon locks `target/debug`; build with `CARGO_TARGET_DIR=target/phase2`.
- To view the desktop UI without Tauri, a fixture page that fakes `window.__TAURI_INTERNALS__` works (see git history; not committed).
- Android emulator here: create a Pixel 6 API 36 AVD with a 6 GB data partition, turn animations off, and set `settings put global hide_error_dialogs 1`: a slow System UI otherwise shows an ANR dialog that swallows test taps. Build the engine with `powershell -File scripts/build-android-native.ps1` (run it from Git Bash, not the PowerShell tool, which turns rustup's stderr into an error). WSL Ubuntu has Rust 1.99 and the Tauri Linux packages for Linux checks; run scripts there with `MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu -- bash <path>`.
- `sync_tests::a_goodbye_shows_why_a_device_left_within_a_second` and `permissions_tests::late_acceptance_and_success_after_cancellation_do_not_break_other_jobs` can fail under heavy CPU load; they pass on their own.
