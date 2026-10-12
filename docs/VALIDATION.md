# Validation record

Development began 11 October 2026; verification continued 12 October. This record distinguishes implemented checks from pending hardware/CI evidence. Exact final results are updated after builds finish.

## Local evidence

- Windows MSVC core/daemon run: 17 passing tests, covering two-sided pairing, streamed/hash-verified files, destination collisions, persistent identity/trust, reconnect, replay/unpaired/corrupt-input rejection, transfer-ID collision, failed-persistence revocation, same-user IPC/single-instance and reused-state ACL protection. One of those tests skips its symlink assertion when Windows lacks symlink creation privilege; 16 checks were exercised locally. Workspace formatting and strict core/daemon/CLI/JNI Clippy pass.
- Desktop TypeScript production build and 12 UI tests pass; Tauri host compiles and its allowlisted-command security test passes. The actual Windows app was inspected in dark/light appearance, including the pairing empty state and Escape dismissal; accessibility exposes named controls. The native preview is in `images/windows-dark.jpg`.
- Final Windows NSIS installer builds (3,389,157 bytes, SHA-256 `cf618a4a5a3b166c9bafb26f286bb26bea034e1aeffea217ea26b8636871d354`). Isolated per-user install, upgrade and uninstall return success. Upgrade/uninstall stop only the installed daemon; an unrelated test daemon survives, the installed executable and registration are removed, and the packaged daemon hash matches the measured binary. Receipt: [windows-installer-smoke.json](benchmarks/windows-installer-smoke.json). Linux installation/servicing and signed release checks remain open.
- Android Kotlin compiles, JVM tests pass and lint passes. Both arm64 and x86_64 release JNI libraries compile using NDK 28.2; `llvm-readelf` confirms 0x4000 (16 KiB) alignment on every LOAD segment for both architectures.
- Android final packaging passes: debug APK, test APK and unsigned release AAB, seven JVM tests (zero failures/errors), lint (zero errors, 17 warnings), byte-identical packaged native libraries and `zipalign -c -P 16 4`. Debug APK is 72,174,964 bytes including unshrunk debug tooling; the shrunk unsigned release AAB is 6,805,669 bytes. Keystore/recovery, UI, FileProvider, actual-app screenshot and real-peer instrumentation are compiled, awaiting execution on an emulator.

## Cross-platform evidence

[Checks run 38239907356](https://github.com/tnewman-afk/oneconnect/actions/runs/38239907356) passed native Windows/Linux formatting, strict Rust lint/tests, desktop production build and UI tests at `accac6d862567200ee06a3fe6c6472aa1321105f`. The first app-build run revealed missing SDK tools on the runner; commit `310e4dd` adds explicit pinned SDK setup. App builds and Android emulator integration remain in verification until a successful run is linked here.

The app workflow builds installers on both operating systems. Android's emulator job checks Compose/Keystore/FileProvider and pairs the app with a real Rust desktop daemon, comparing independent codes before approval and checking text/file hashes in both directions. A committed workflow is not itself a passing result; inspect the linked Actions run for the exact revision.

The current Windows host has no working Android emulator acceleration. The local emulator did not boot; no phone-to-desktop success is inferred from compilation. Linux KVM CI supplies the emulator test path. A physical Android phone, two real LAN computers, KDE/GNOME Wayland sessions, loss/reconnect under Wi-Fi changes and long battery tests remain necessary before consumer readiness.

## Performance status

An initial Windows release-daemon measurement is recorded in [windows-idle.json](benchmarks/windows-idle.json): 30.35 seconds, 9.533 MiB average working set (9.551 MiB peak), and 0.1545% of one CPU core. Discovery was enabled and no peers were paired. Host: Windows 11 Home, Intel Core i7-10700KF. The report identifies the exact binary SHA-256. This is a small initial measurement, not a result for the paired-idle or consumer performance gates.

The architecture bounds stream buffers, jobs, snapshots and history, and pauses hidden desktop polling. UI process-tree memory, startup/frame timing, large-file throughput and Android battery still require measurements. Benchmarks must state hardware, commit and network/disk conditions.

## Release gates still open

Full KDE parity, QR pairing, persistent resume/directories, photo browsing, remote relays, feature grants, system integrations, compatibility adapter, signed installers/updates, security review, accessibility/localization, Linux installation/servicing and physical-device validation remain open. Development artifacts are alpha builds, not a consumer release.
