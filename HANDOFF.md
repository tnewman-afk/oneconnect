# Handoff: redesign Phases 2–4

For the next agent picking up this work. Read the latest follow-up first, then `plan.md` → phase progress (§14). Earlier sections retain the history of their own verification.

## 23 December 2026 (branch `production-ready`)

Read the [release review](docs/RELEASE_READINESS.md) first: what was fixed, what was checked and what is open. In short: reconnecting, forgetting, waiting sends and the Wi-Fi to Bluetooth hand-over fixed in the engine, event-driven Android background work, [Shizuku](docs/SHIZUKU.md) setup and features, and one neutral [interface](docs/DESIGN.md).

- `crates/core/examples/peer.rs` is a bare device for testing a phone without touching this computer's clipboard, input or running app.
- `apps/desktop/preview.html` shows the desktop interface over sample devices (development only, not in the build).
- `ShowcaseTest` draws the Android screens. The Android UI suite has 32 tests.
- Next: a real HyperOS phone (autostart, battery policy, Bluetooth), then signing.

## 11 December 2026

See the [release review](docs/RELEASE_READINESS.md) for changes since the October build, verification and open hardware and distribution checks. Dispatched Android sends now have startup recovery. The remaining picker queue is still tied to the process.

## 29 October, night: Phase 4 built (branch `phase-4b`)

Every Phase 4 item is built; `plan.md` → Phase 4 table has each one's scope, tests and what is left. What still stands between Phase 4 and its gate:

- **Security reviews before release:** guest sharing (4.10) and the remote-control accessibility service (4.5), as the gate asks.
- **Physical-device checks** (`docs/VALIDATION.md`): telephony with real dialer and messaging apps (4.12), pen with a real stylus (4.6), shared mouse and keyboard across two PCs (4.7), Bluetooth between real devices (4.11), Linux notifications on a GNOME/KDE session (4.13), remote control on a phone or Android TV (4.5).
- **Not built, by limit or decision:** a Linux PC as the controlling side of shared mouse and keyboard (needs the InputCapture portal + libei) and Wayland receivers; message search/history and MMS pictures on the PC (notification-based telephony, decision A); Windows PC → phone notifications (no listener for unpackaged apps); text from guests (declined so everything from a stranger is asked about); Android sends across an app restart.
- **Checks run locally on `8fc7d9e`** (GitHub Actions still blocked by billing): Windows fmt, strict workspace Clippy, workspace tests (117 core, 25 daemon, 3 IPC, FFI), shared strings, desktop build and 167 tests, fixture IPC test, desktop native release tests (32), Android native libs, assemble/androidTest/bundleRelease, unit tests and lint; Linux (WSL) fmt, Clippy, workspace tests, desktop native tests (33); emulator API 36: UI suite 26/26 (it caught a phone-width group bug, fixed), peer rounds 1–3 pass, report verifier passes.

## 29 October, late: Phase 4 build-out (branch `phase-4b`, pushed, no PR yet)

The owner asked to build all of Phase 4. Stopped here because the laptop battery was running out.

- **Done on `phase-4b`** (each item has its own commit; `plan.md` → Phase 4 table has the details):
  - durable sends;
  - device groups: engine, desktop and Android;
  - 4.4 PC → phone keyboard (`RemoteKeyboard.kt`, desktop `TypePad.tsx`; the window may send only text and named keys on `input`);
  - 4.9 Automations (low-battery alert, grouped presets);
  - 4.10 Guest sharing (`guest.rs`; **needs a security review before release**);
  - 4.8 Focus sync, phone → PC (`status.dnd`, `followFocus`, `crates/daemon/src/focus.rs`).
  - 4.11 Bluetooth fallback (core `bluetooth.rs`, Android `BluetoothLink.kt`, daemon `bluetooth.rs`; Wi‑Fi always wins);
  - 4.7 shared mouse and keyboard, Windows controlling (`share.rs`, `keymap.rs`; receivers Windows, X11, Android tablets);
  - 4.6 drawing tablet (`pen` channel, Android `PenTablet.kt`, daemon `pen.rs`, udev rule in deb/rpm);
  - 4.5 remote control (`RemoteControl.kt` accessibility service, desktop `RemotePad.tsx`; **needs a security review before release**);
  - 4.13 Linux PC → phone notifications (`notes.rs`, `PcNotifications.kt`) and folders shared from the phone (`PhoneFolders.kt`, desktop `PhoneFolders.tsx`);
  - 4.12 calls, messages and contact names, the Play-safe part (`Telephony.kt`; desktop `CallBar`/`MessagesPanel` in `PhoneShared.tsx`; host `phone_note`). No SMS or call-log permission; contacts optional.
- **Last commit, focus sync:** the core tests, desktop build plus 162 tests, Android unit tests and lint, and workspace Clippy passed. The new host test `a_followed_phone_in_do_not_disturb_pauses_notifications` then passed too (desktop native 32/32).
- **Not yet run on Linux/WSL or the emulator** since PR #4: the Android UI test `aGroupChoosesItsDevicesAndSendsToAllOfThem` is new, so raise the suite count from 25 to 26 in `scripts/test-android-ui.mjs` (its `OK (25 tests)` assert) and `docs/benchmarks/verify-android-qr-integration.mjs` (`ui.tests` 25) before the next emulator run. Rebuild native libs and APKs first (the FFI changed). Stop the dev app before peer rounds (port 45454).
- **Remaining Phase 4:**
  - 4.12 leftovers: message search/history, MMS pictures on the PC (see plan row);
  - 4.7 leftovers: a Linux PC as the controlling side (InputCapture portal + libei) and Wayland receivers;
- **Gaps closed 29 Oct:** folders from Android (`OutgoingTrees.kt`), guest sends from Android, folders to offline group members, notification routing to the PC in use. Text from guests is declined by decision (see plan 4.10). Android sends don't survive an app restart (staged copies are cleared).
- **Then:** open a PR from `phase-4b` and merge (GitHub Actions is still blocked by billing; run checks locally as above).

## 29 October: PR #3 merged, local CI, Phase 4 started

- **PR #3 merged** into `main` (`db9187b`) with every GitHub check green. Two CI fixes went in with it: the Android report verifier now takes the test count from the report (it still expected 12 of the 25 tests), and emulator APK installs get 3 minutes (a fresh CI emulator hit the 30-second adb limit).
- **GitHub Actions is blocked by billing** ("recent account payments have failed or your spending limit needs to be increased"): the post-merge runs on `main` never started. The owner asked for checks to run locally until that is fixed.
- **Local CI on `main` (`db9187b`)** — all of `checks.yml` and the build/test steps of `builds.yml`:
  - Windows: fmt, strict Clippy, workspace tests, shared-strings check, desktop build and tests, fixture IPC test, desktop native tests (29, release), Android native libs, Gradle assemble/bundle/unit tests/lint, daemon release: all pass.
  - Linux (WSL Ubuntu): fmt, Clippy, workspace tests, desktop native tests: all pass.
  - Emulator (API 36): UI suite 25/25; peer rounds 2 and 3 pass; round 1 timed out waiting for codes with the desktop fixture seeing no device. The owner's dev daemon was listening on `0.0.0.0:45454`, the fixture's port, so round 1 may have dialled it. **Run the peer rounds with the dev app stopped.**
  - Environment notes: `npm ci` in the main checkout fails while the dev app runs (Vite's `esbuild.exe` is locked) and left `apps/desktop/node_modules` without `typescript`; run `npm ci --prefix apps/desktop` once the dev app is stopped. Desktop JS checks were run in a scratch worktree instead. WSL scripts must `source ~/.cargo/env`. `cargo test --release -p oneconnect-desktop` needs `src-tauri/binaries` staged.
- **Phase 4** is on branch `phase-4` (pushed, no PR yet). `plan.md` → "Phase 4 plan" has the ordered list 4.0–4.13 and three decisions taken while the owner was away (Play-safe telephony first; opt-in Android accessibility service; portals/libei on Linux with uinput only for the pen). The owner dropped the KDE adapter.
  - 4.0 ledger re-audit: done.
  - 4.1 transport-neutral sessions: done (`Link`, generic `run_session`, in-memory session test).
  - 4.2 resumable transfers, part 1: done (`resume.rs`, `FileResume`, `files.resume` capability, `resume_tests.rs`).
  - 4.2 part 2, folders: engine (`folders.rs`, `FolderOffer`/`FolderFile`, `folders_tests.rs`), desktop (send by Send folder, palette or drop; receive; Activity/notifications once per folder) and Android receiving (`Download/OneConnect/<folder>/…`). Both apps list `files.folders`. Not built: sending a folder from Android. **Not yet exercised on an emulator or real devices.**
  - Checks on `phase-4` (`b40651b`): Windows fmt, strict Clippy, workspace tests (102 core), desktop native (30, release), desktop build and 157 tests, shared strings, Android unit tests, androidTest compile and lint; Linux fmt, Clippy, workspace and desktop native tests on the folder commits.
  - Remaining in 4.2: send queues that survive a sender restart, and folders from Android.
- **Owner's dev environment:** my first local `npm ci` (blocked by the running dev app's `esbuild.exe`) had deleted most of `apps/desktop/node_modules`. It was restored by copying the missing entries from a clean install of the same lockfile without overwriting anything; the top-level listing now matches and the build and tests run in the main checkout. If the dev server misbehaves, stop it and run `npm ci --prefix apps/desktop`.
- **Emulator pass on `phase-4` (`313ece1` code, API 36, dev app stopped):** UI suite 25/25; peer rounds 1–3 pass (round 1 now passes too, so the earlier failure was the dev daemon on port 45454); report verifier passes. New `--folders-and-resume` round on the real Android engine: a nested folder arrives with every file in place and identical; a 64 MiB desktop → phone file cut at 16.9 MB (the desktop dials the phone over `adb forward`, replacing its session) waits, continues from 17.4 MB rather than from zero, and lands identical with no partial left. The interruption needs the desktop's identity to sort first, so the script exits 3 for "run this round again" (about half of rounds); it is not in CI yet. Removing `adb reverse` does not cut live connections. Report: `.artifacts/android-integration/phase4/result.json`.
- **PR #4 merged** (`5eaa36b`) without GitHub checks (billing); work continues on `phase-4b`.
- **Durable sends (`phase-4b`):** `sends.rs` keeps unfinished sends to resume-capable devices in sealed `sends.bin`; after a restart they wait and continue. The shared `drive_send` replaced both send loops; it must *await* its final `Cancel` (a non-waiting send lost it under backpressure; `permissions_tests::negative_completion…` caught that).
- **Device groups (`phase-4b`):** engine (`groups.rs`, sealed `groups.bin`, daemon actions, `groups` event) and desktop (sidebar Groups, `GroupPage.tsx`, `select_files_for_group`, "It's mine" → My devices). Android ignores the `groups` event until it gets its screens. Checks: Windows/Linux fmt, Clippy, 105–107 core tests, desktop native, desktop build + 158 tests including axe on a group page, Android unit tests and lint.
- **Next:** the rest of 4.2, 4.3 device groups and 4.4 the PC → phone keyboard. Open a PR from `phase-4` when ready; GitHub CI will not run until billing is fixed.

## 28 October decision: Phase 2 manual checks waived

The owner explicitly requested writing off the remaining Phase 2 manual accessibility and usability checks because participants are unavailable. Mark these **waived by owner**, not passed: participant task completion/timings/observed step counts, the 6–8-person round and SUS ≥ 80 target, and manual screen-reader/keyboard/scaling/high-contrast/reduced-motion passes. They no longer block Phase 2 progression. Automated accessibility and step-count checks retain their recorded results. Do not invent a SUS score, participant feedback or manual accessibility evidence. Other platform checks, Phase 3 physical-device validation and unrelated security/release gates remain open.

## 28 October follow-up: desktop service and permission switches

- The running development desktop and its `target/debug/binaries` daemon were older than the checkout and staged service. The desktop rejected Phase 3 grants with `unknown variant ring/lock/input/commands`, listing only the original six grant names. Rebuild the native host as well as the frontend, and refresh the daemon actually loaded from the executable's resources; updating `dist` or `src-tauri/binaries` alone does not update an already running process.
- Fixed leaked webview subscriptions exhausting the daemon's 16 same-user IPC slots. One cancellable async subscription belongs to the main window; replacement, effect cleanup and window destruction release it even with no engine events. The tray retains its own independent subscription. A 40-cycle quiet-stream test checks slot reuse; lifecycle tests cover delayed cleanup from an older subscription.
- Added missing Tauri permissions for stream cleanup, shared-library picking/previews and PC quick-action/folder settings. A frontend/native boundary check requires every frontend invocation to appear in a permission enabled for the main window.
- All 18 grant names now have a native-to-daemon regression that blocks, enables and checks each field, then restarts the disposable engine and verifies persistence. These tests use generated identities and do not change the real phone's grants.
- The full suite exposed a remaining goodbye race: `read_session` could see `stopped` before `bye_written`, exit and abort the writer before it sent the reason. It now drains during that interval; the existing shutdown deadline still bounds cleanup. A deterministic pending-writer test covers this ordering and verifies that stopped engines ignore incoming pings.
- Windows checks: **94 core + 15 daemon + 3 IPC + 29 native desktop tests pass**, along with **155 frontend tests**, TypeScript/production assets, formatting and strict Clippy for the affected packages. The first unrestricted core run reproduced the goodbye failure; the final unrestricted run passes after the fix. Android, Linux and physical feature actions were not revalidated in this follow-up; retain the Phase 3 device gate.
- Rebuilt and relaunched the development host and service from the current working tree. The target, staged and loaded daemon copies have the same SHA-256. Identity/key/trust files were retained at rebuild. A direct LAN reconnect reached the phone while the stored Tailscale endpoint was unreachable; the unlocked visual pass then observed a pairing request complete during user interaction. The final snapshot has two paired entries (the older one offline), one online paired phone and no pending requests. Identity/key hashes remain unchanged; the trust file now reflects the later pairing/settings changes. After unlock, the current phone shows Connected, battery and live latency; Ring, Lock, Keep awake, Open links, Input and Commands are enabled with no parser errors. The assistant only inspected these controls and did not trigger physical feature actions. Receipt: `docs/benchmarks/windows-desktop-recovery.json`.

## Where things stand

- Branch `codex/redesign-plan`, not pushed. Phase 2 commits: `7dcba54` (shared tokens/strings, desktop shell, host), `be1e091` (Android navigation and integrations), `eb2cc7e` (ask before receiving, send later for text, lasting Activity), `870e7ef` (Send to, Android 17 local network, Android checks/unread/privacy), `dd129a8` (Show my code), `5c80f62` (global shortcut), `a25157a` (docs), `762fac6` and `4aa2957` (scanner and Media strings), `0f66241` (send later for files), `ed3a137` (Android text outside composition onto shared strings), then the commit that finished Phase 2's implementation items (see below).
- Every Phase 2 implementation item is done. Automated desktop/Android accessibility and step-count checks, emulator tests and Linux evidence are recorded below. The owner waived participant usability and manual accessibility requirements on 28 October; other outstanding platform checks remain in `plan.md`. Phase 3 is in device validation.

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

- **Waived by owner, 28 October:** the usability round (6–8 participants, SUS ≥ 80), observed participant step counts/timings and manual accessibility passes, including TalkBack, NVDA, Narrator and Orca. Participants are unavailable; no human-test results are claimed and these items are no longer blockers.
- The API 37 emulator image crash-loops on this machine (surfaceflinger aborts in every GPU mode), so the Android 17 local-network prompt, Tailscale ranges under it and the Pause tile still need an Android 17 device or a working image. Windows toast clicks and Linux notification buttons were built and tested in code, not clicked by hand; a desktop GNOME/KDE session is still needed for them and the no-tray notice.

## Phase 3

See `plan.md` → "Phase 3 progress"; every Phase 3 feature is built. Two engine paths carry them:

- **Actions** (`crates/core/src/actions.rs`): things one device asks another to do (Ring, Lock, Keep awake, Open on device). PC side `crates/daemon/src/actions.rs`, phone side `Ringer.kt`.
- **Channels** (`crates/core/src/channel.rs`): features whose payloads only the platforms understand (volume, calls, notifications, input, quick actions, folders, photos, clipboard images). PC side `crates/daemon/src/channels.rs` (+ `clipboard.rs` for images), phone side `PhoneListener.kt` (notifications, media), `PhoneShare.kt` (volume, calls, photos, requests), `PcControls.kt` and `RemoteInput.kt` (the phone's screens for a PC). A new channel needs: an entry in `CHANNELS` with its grant, the name in the daemon and Android `extra_features`, and `<grant>.share` on the device that owns the thing so the other side offers it. Anything that acts on a device must check `granted` and `channel_allowed` again.

Left for a device pass (see `docs/VALIDATION.md`): notification access, media sessions, photo permission, call pausing, `SendInput`/`xdotool` input and the widget on real hardware. PC → phone notifications and phone-side shared folders are not built.

CI follow-up (PR #2 was merged before its last CI run finished): the "Android UI and encrypted desktop integration" job had failed on this branch since Phase 1. Fixed in the merge: the emulator setup (phone-sized device, unlocked user, hidden ANR dialogs), the native integration test's stale expectations (scan consent, sent messages in Activity) and the report checker's test count (25). Locally the UI suite passes 25/25 and the desktop round trip 3/3, but confirm the job is green on `main`'s next run and fix anything left.

## Next session (2026-10-28, picked up from here)

- `main` = PR #2 merge (ad8c5ce). `codex/redesign-plan` is ahead of `main` by ChatGPT's `ade2fd8` (desktop service lifecycle, Tauri permissions for `pc_settings`/`set_pc_settings`/`add_shared_folder` and library commands, IPC tests) plus a test-timing fix for `cancelled_caller_before_hello_cannot_register_a_late_session` (it asserted before session cleanup could run).
- To do, in order: confirm CI on `codex/redesign-plan` is green (fix anything red); open a PR into `main` and merge; confirm the Android emulator job on `main` (a re-run of run 40775601689 was in progress: one UI test, `opensALinkOnAPcThatAllowsIt`, failed with "No compose hierarchies found", which looks like emulator timing; if it repeats, make that test wait for the screen); rebuild the Windows installer (`cd apps/desktop && CARGO_TARGET_DIR=../../target/phase2 npx tauri build`; output lands in `apps/target/phase2/release/bundle/`) and the Android APK (`./gradlew.bat :app:assembleDebug`; release builds need signing).
- The Windows installer built before `ade2fd8` lacks the Settings > Quick actions / Shared folders permissions: don't hand that build out.
- Then Phase 4 (plan.md §14).

## How to work in this repo (learned the hard way)

- Shared text and colours: edit `packages/strings/en.json` / `packages/design-tokens/tokens.json`, then run `node scripts/generate-shared.mjs`. No `=0` plural branches (Android can't express them). Desktop TSX must use `t()`. On Android every Kotlin file is checked: composables use `stringResource`, other code returns `UiText` (`UiText.kt`) or resolves resources; mark a deliberate literal `// not interface text`. Host Rust strings come from keys under `notify.`, `tray.` and a few others (`HOST_PREFIXES`).
- Android Gradle needs JDK 21: `JAVA_HOME="/c/Program Files/Microsoft/jdk-21.0.12.101-hotspot" ANDROID_HOME="$LOCALAPPDATA/Android/Sdk" ./gradlew.bat :app:testDebugUnitTest :app:compileDebugAndroidTestKotlin :app:lintDebug --offline`. `assembleDebug` needs native libs that aren't built locally. Lint rejects `LocalContext.current.getString` in composables; hoist `stringResource` instead.
- Long inline Python heredocs in the Bash tool sometimes fail to parse; write edit scripts to the scratchpad and run them by path.
- The desktop host (`apps/desktop/src-tauri`) is excluded from CI clippy but included in `cargo fmt --check`; `src/strings.rs` is generated and marked `#[rustfmt::skip]`. If a dev build of the app is running, its daemon locks `target/debug`; build with `CARGO_TARGET_DIR=target/phase2`.
- To view the desktop UI without Tauri, a fixture page that fakes `window.__TAURI_INTERNALS__` works (see git history; not committed).
- Android emulator here: create a Pixel 6 API 36 AVD with a 6 GB data partition, turn animations off, and set `settings put global hide_error_dialogs 1`: a slow System UI otherwise shows an ANR dialog that swallows test taps. Build the engine with `powershell -File scripts/build-android-native.ps1` (run it from Git Bash, not the PowerShell tool, which turns rustup's stderr into an error). WSL Ubuntu has Rust 1.99 and the Tauri Linux packages for Linux checks; run scripts there with `MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu -- bash <path>`.
- The goodbye failure formerly attributed to CPU load has a concrete reader/writer race fixed in the 28 October follow-up above. `permissions_tests::late_acceptance_and_success_after_cancellation_do_not_break_other_jobs` has historically been load-sensitive; it passed this follow-up's full run.
