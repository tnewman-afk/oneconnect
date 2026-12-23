# Feature ledger

Historical snapshot of the first development alpha. See the [release review](RELEASE_READINESS.md) and [implementation progress](../plan.md) for later changes. **Implemented** means real source paths exist; validation is recorded separately in [VALIDATION.md](VALIDATION.md). **Partial** lists the implemented subset. **Planned** means no consumer implementation is claimed. Platform restrictions are recorded before enabling a feature.

## OneConnect alpha

| Capability | Windows / Linux | Android | Remaining acceptance work |
| --- | --- | --- | --- |
| Discovery and manual numeric address | Implemented mDNS + UDP beacon + address; Nearby list follows renames and removals | Implemented mDNS + UDP beacon + address | Real home/guest network, firewall/refused permission tests. |
| Code comparison, both-side pairing, trust and forgetting | Implemented exact connection receipts and explicit incoming selection | Same, with service-owner reply gating | Physical-device usability; grants for additional features. |
| QR invitations | Implemented single-use display, expiry and cancellation; a scanned code asks one "Add …?" question instead of a code comparison | Implemented offline camera scanner, receipt-owned connection and the same one-question approval when the phone shows the code | Real Windows/Linux display scanning, camera denial/rotation and physical-device lifecycle; security review of skipping the comparison. |
| Per-device sharing controls | Implemented sentence-style controls in device settings ("<device> can" and a read-only "You can" with Ask), persisted and enforced in Rust; Send you files can be Accept automatically, Ask each time or Don't allow; Choose what to share after pairing | Same, in the device screen's settings | Grants for future notifications, photos, input and commands; access history. |
| Battery level and charging | Implemented Windows/Linux native providers and fresh remote gauges | Implemented system broadcasts and fresh remote gauges | CI verifies opt-in and withdrawal across three fresh Android pairings; physical laptops/phones, sleep/charging transitions and privacy usability remain. |
| Reconnect after trusted peer restart | Implemented shared engine: stable port 45454 with saved fallback, both sides dial with backoff and address racing, goodbyes on quit/pause/sleep, UDP beacon fallback | Same engine; network-change callback | Loopback tests restore a session within 3 s of either side restarting, without discovery. Real Wi-Fi changes, sleep/resume, NAT/tailnet endpoints and service lifecycle remain. |
| File and selected-photo sending | Implemented native selection or OS drop of up to 32 regular files or a whole folder (Send folder, to devices that receive folders; structure kept, one decision per folder), sequential queue, progress/cancel, hash check; send later to paired offline devices, up to seven days while the app runs; Open and Show in folder for received files (programs are only shown); ask before receiving | Implemented SAF/share selections, Direct Share targets, one-at-a-time preparation and queue; send later to paired offline devices with seven-day expiry and retained SAF grants where available; received files saved to Downloads/OneConnect (or kept private); Open/Share | Directories, restart resume, quotas, open-folder preference, physical picker/provider/lifecycle tests. Pending file queues clear on process exit on both platforms. |
| Text and URL sharing | Implemented composer with link detection, one Activity thread per device, Copy/Open link, delivered/opened receipts; send later to offline devices (7 days); Activity kept across restarts, sealed, 7-day default | Same engine; composer, Activity, notification Copy/Open link | Physical-device lifecycle and history recovery after an identity change. |
| Clipboard | One-click Send clipboard; opt-in sync, event driven on Windows, checked only while enabled on Linux; sensitive copies skipped | Manual replacement; opt-in sync on clipboard change while focused, or from any app with [Shizuku](SHIZUKU.md); sensitive copies skipped | Android background reads are restricted; X11/Wayland change events, physical OEM and compositor coverage remain. |
| Background connection | Independent per-user daemon; tray menu, start at sign-in in tray mode, single instance and `oneconnect://` links, window created on demand; file-manager Send to (Windows SendTo, Dolphin, Nautilus, Nemo, Thunar); opt-in Ctrl+Alt+V Send clipboard; without a tray host, a "still running" notification and Quit in Settings | Connected-device foreground service that starts again after a restart or update; first-run setup of permissions and battery limits, in one tap with [Shizuku](SHIZUKU.md); OneConnect on/off and Send clipboard Quick Settings tiles, and app shortcuts | Manufacturer/battery tests; file-manager entries on each desktop. |
| Device names and status | A rename reaches connected devices at once (`profile` message) and is saved on them; real computer name by default; status shows round-trip time, Paused/Asleep and last seen | Same engine; phone name from system settings | Loopback test: rename visible on the peer in under 300 ms and after its restart. Physical LAN latency not measured. |
| Appearance | Shared design tokens; dark (default) / light / match system; motion, text size (90–150%) and density settings; single-pane layout below 760 px; contrast-checked tokens (automated test), 12 px minimum text, forced-colours styles | Shared design tokens; dark (default) / light / match system; control borders at 3:1; navigation rail and two-pane layouts on wider screens | Screen-reader, 200% zoom, reflow and low-end-device review. |
| Device-first interface and help | Device list and device page, command palette, keyboard shortcuts, connection help with real checks (network, discovery, port, Windows network type and firewall rule, Tailscale) | Devices / Activity / Settings with a pushed device screen; unread counts; privacy overview and connection checks; Show my code; Android 17 local network permission flow (ready for target SDK 37) | Usability round and step-count observation. |
| Connections across networks | Existing reachable/Tailscale address, manual or QR | Same | Built-in NAT traversal, relay, relay auth/revocation. |
| Shared file/photo library | Explicit published copies, browse/download and photo previews | Explicit SAF copies, browse/download and photo previews after download | Whole-gallery/album access, large-library indexing and backup remain planned. |
| PC media controls | Windows system sessions; Linux playerctl/MPRIS | Device controls and remote media notification | OEM island eligibility and additional player/physical Linux coverage. |
| Activity notifications | Native notifications for files, text, links, pairing requests and file offers while the window is in the background; a click opens that device or pairing request, with Accept/Decline and Open link buttons | Transfer progress/cancel, media controls, Open/Share/Copy/Open link and Accept/Decline actions, live update requests, optional Xiaomi payload | Desktop clicks on each notification server and Windows build; Xiaomi app/scenario approval and physical-device validation. |
| KDE protocol interoperability | Not planned | Not planned | Dropped by the owner on 29 Oct 2026: OneConnect devices do not connect to KDE Connect devices. The plugin inventories below are a feature checklist. |

## Audited KDE desktop plugin inventory

Reference: [31 plugin directories at `98afc345`](https://github.com/KDE/kdeconnect-kde/tree/98afc3455afce3b1a79145975077f39ab78e4a63/plugins). Rows describe OneConnect's coverage, not claims about identical implementation or OS support. Each planned row needs an actual provider, grants and a direction-specific integration test before changing status.

| Upstream plugin | OneConnect status | Provider / acceptance requirement |
| --- | --- | --- |
| battery | Implemented | Windows/Linux native readings, per-peer opt-in, charging badges and stale-state expiry; physical hardware validation remains. |
| clipboard | Partial | Explicit send/copy, automatic shared clipboard for text and **images** (PNG over the file path, announced on the clipboard channel, echo-safe, sensitive clips skipped) and **Clipboard history** in Activity. |
| connectivity-report | Done | **Phone status** from a phone that allows it: signal, network, free storage and ringer under the device name. |
| contacts | Planned (Phase 4, 4.12) | Scoped Android contact access; search/share and denied permission. |
| digitizer | Planned (Phase 4, 4.6) | Pressure/input provider, Linux backend and supported Windows input path. |
| findmyphone | Done | **Ring** both ways: a grant on the device that rings (on by default for your own device), alarm on Windows (`PlaySound`) and Linux (`paplay`/`canberra-gtk-play`), stop from either side or the notification, 30 s limit. |
| findthisdevice | Done | Covered by **Ring**: a PC rings when an allowed device asks and stops from either side, its notification or after 30 s. |
| lockdevice | Done | **Lock** phone → PC behind a "Lock this PC" grant (off by default); Windows `LockWorkStation`, Linux `loginctl lock-session` or `xdg-screensaver lock`; refusals reported to the asking device. Lock state display remains. |
| mmtelephony | Not planned | Linux phones with a modem are out of scope (plan §14, Phase 4, item 4.12); revisit on request. |
| mousepad | Done | Touchpad and keyboard input from a phone behind "Use the touchpad and keyboard" (off by default): Windows `SendInput`, Linux `xdotool`; a fixed key list, text without control characters. |
| mpriscontrol | Done | Windows media sessions and Linux playerctl/MPRIS with per-peer consent; **volume and mute** (Windows endpoint volume, Linux `wpctl`) under the same grant. |
| mprisremote | Done | Controls a phone's player and volume when the phone allows it. |
| notifications | Done | Phone notifications in a Notifications tab and as native notifications: inline reply, the notification's own actions, Dismiss, "Don't share" an app. |
| pausemusic | Done | "Pause media during its calls" per phone (needs media control): pauses on ringing or a call, resumes after. |
| ping | Done | **Test connection** on the device page and in device settings shows the round-trip time; liveness uses the engine's own `ping` with nonce. |
| presenter | Done | Next/back, start, end and black screen as keys under the touchpad grant. |
| remotecommands | Done | Sends only a configured action id; results reported to the asking device. |
| remotecontrol | Planned (Phase 4, 4.5) | Pointer and TV-layout keys from the PC to a phone or Android TV; needs the Android accessibility service (decision B). |
| remotekeyboard | Planned (Phase 4, 4.4) | Keyboard sender; layouts, Unicode and modifier-release checks. |
| remotesystemvolume | Done | Volume slider and mute for a device that allows media control. |
| runcommand | Done | **Quick actions** behind "Run quick actions" (off by default): Lock, Sleep, Shut down, Mute and the person's own commands from Settings, run by id only; never peer text. |
| screensaver-inhibit | Done | **Keep awake** behind a grant (off by default); Windows execution state on a held thread, Linux `systemd-inhibit`; released on Let it sleep, grant revocation or disconnect. Automations (while presenting or playing) remain. |
| sendnotifications | Planned (Phase 4, 4.13) | Linux: capture through the session bus with app filters and consent. Windows: no listener for unpackaged apps, documented as an OS restriction. |
| sftp | Done | **Shared folders** chosen in Settings, browsed and downloaded under "Browse your shared files": relative paths only, no `..`, links can't leave the folder. |
| share | Partial | Files/text/links and up to 32 selected files in a process-owned queue; folders, persistent queues and shell/browser integration remain. |
| shareinputdevices | Planned (Phase 4, 4.7) | Cross-edge pointer sharing; compositor/OS capability and focus safety. |
| shareinputdevicesremote | Planned (Phase 4, 4.7) | Receiver counterpart with grant/session/revocation. |
| sms | Planned (Phase 4, 4.12) | Notification-based Messages first (decision A); full conversations need SMS access and a store decision. |
| systemvolume | Done | This PC's volume shared with and changed by allowed devices. |
| telephony | Planned (Phase 4, 4.12) | Android call events and platform restrictions. |
| virtualmonitor | Planned (Phase 5, Second screen) | Native display/RDP adapter; session consent, teardown and host compatibility. |

## Audited KDE Android plugin inventory

Reference: [24 implementations at `7bd17a75`](https://github.com/KDE/kdeconnect-android/tree/7bd17a756ec25b566f14372f1462752a20d051e5/src/main/java/org/kde/kdeconnect/plugins). Distinct send/receive and permission boundaries remain separate rows.

| Upstream plugin | OneConnect status | Android provider / acceptance requirement |
| --- | --- | --- |
| battery | Implemented | Protected system battery broadcasts, owner-gated provider lifecycle and default-off disclosure; physical/OEM validation remains. |
| clipboard | Partial | Explicit send and copy; shared clipboard for text and images while the app is focused (Android's background limit); received images go on the clipboard. |
| connectivityreport | Done | Signal, network type, free storage and ringer shared with devices allowed "See your phone status". |
| contacts | Planned (Phase 4, 4.12) | Contacts permission, opt-in scope and denied access. |
| digitizer | Planned (Phase 4, 4.6) | Drawing surface pressure data and peer capability. |
| findmyphone | Done | The phone rings on the alarm stream (heard in silent mode), with a Stop notification and in-app dialog, and stops after 30 s. Ring a PC or phone from the device screen. |
| findremotedevice | Done | Covered by **Ring**: ring a PC or phone from the device screen, shown only when that device allows it. |
| inputdevicesreceiver | Planned (Phase 4, 4.7) | Explicit enabled input receiver and session boundary. |
| mousepad | Done | Touchpad (drag, tap, two-finger scroll, hold or two-finger tap for right-click), typing and keys for a PC that allows it. |
| mousereceiver | Planned (Phase 4, 4.5) | Optional Accessibility integration; user enablement and store review. |
| mpris | Done | Controls a PC's player, its volume and mute. |
| mprisreceiver | Done | With notification access, shares the active media session and carries out play, pause, next, previous and seek from allowed devices. |
| notifications | Done | With notification access, shares clearable notifications with devices allowed "See your notifications"; carries out reply, actions and dismiss; muted apps are never shared. |
| ping | Done | **Test connection** on the device screen shows the round-trip time. |
| presenter | Done | Big Next and Back, volume keys, start, end and black screen. |
| receivenotifications | Planned (Phase 4, 4.13) | Shows a Linux PC's notifications; notification permission, remote content and safe reply routing. |
| remotekeyboard | Planned (Phase 4, 4.4) | Keyboard sending and layouts/modifiers. |
| remotekeyboardime | Planned (Phase 4, 4.4) | Optional input method enabled by user; clear active sender and teardown. |
| runcommand | Done | A PC's quick actions on the device screen, asking first for sleep, shut down and the person's own actions. |
| sftp | Partial | Browses and downloads from a PC's shared folders; sharing phone folders is Phase 4, 4.13 (the phone shares files through the library today). |
| share | Partial | SAF/share text/link/files/photos, up to 32 selected files and sequential preparation; folders and restart resume remain. |
| sms | Planned (Phase 4, 4.12) | Notification-based Messages first, no SMS permission (decision A); full conversations need a store decision. |
| systemvolume | Done | Media volume and mute shared with and changed by devices allowed to control media. |
| telephony | Planned (Phase 4, 4.12) | Call events under platform permissions and policy. |

## Additions and release gates

| Addition | Status | Gate |
| --- | --- | --- |
| Durable verified resume and queues | Partial (Phase 4, 4.2) | Resume after a disconnect or receiver restart is implemented between devices listing `files.resume`: the receiver keeps what arrived, the sender waits up to 10 minutes and continues from that offset, and the whole file is hashed again before publishing (`resume_tests.rs`). Sends to such devices also survive a sender restart (`sends.bin`, sealed, 7 days) on the desktop. Folders are implemented (desktop sends and receives, Android receives). Android sends across an app restart remain. |
| Gallery, album access, selective backup | Planned | Scope grant, 50,000-item browse, original hashes and restart-safe backup. |
| Device groups and routing | Planned (Phase 4, 4.3) | Explicit destination membership and revoked-device exclusion. |
| Built-in secure remote transport | Planned | Invitation auth, trusted identities, direct/relay tests and optional self-hosting. |
| Screen sessions and remote control | Planned | Per-session Android MediaProjection/desktop portal consent and visible stop. |
| Safe two-way sync | Planned | Conflict copies, case collisions, deletions and version recovery. |
| CLI and browser workflows | Partial | Real redacted diagnostics/smoke CLI; consumer send automation/browser extension absent. |
| Signed distribution and updates | Planned | Installer signatures, authenticated updates/rollback and install/uninstall testing. |
| Performance and accessibility | In validation | Publish real measurements and keyboard/screen-reader/contrast results. |

Android's normal background clipboard, sensitive-notification redaction, SMS store policy, MediaProjection consent and Wayland compositor differences are constraints, not completed features. See the accepted plan's primary-source references for the platform rules.
