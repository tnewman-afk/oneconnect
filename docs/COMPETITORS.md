# Competitive review

## 24 October QR milestone review

Rechecked [LocalSend's setup and FAQ](https://localsend.org/) and [Syncthing's synchronization design](https://docs.syncthing.net/users/syncing). LocalSend keeps account-free nearby sharing to a short install/select/send flow and offers optional PIN verification. That sets a useful usability standard for OneConnect's pairing: put Scan a code before manual address entry on Android, retain discovery/address recovery, and show the comparison step clearly after scanning. Our additional verification steps are a trust choice, not evidence of better usability; time-to-pair and physical-camera success still need measured comparison.

Syncthing's verified block reuse, retained temporary data and explicit conflict copies remain a stronger recovery baseline. QR pairing removes address typing but does not improve transfer recovery. Durable manifests/resume and directory queues therefore remain priorities before backups or synchronization are offered. OneConnect still publishes only complete hash-verified files and preserves filename collisions. This review uses primary documentation; it does not claim comparative speed, battery life or a completed reference-device test.

Reviewed 11 October 2026. This is a source-backed capability review, not a measured ranking. OneConnect is an alpha and is not yet the strongest tool in this category. Benchmarks must use the same devices, files, network and task instructions.

| Reference | Where it sets a stronger standard today | OneConnect response |
| --- | --- | --- |
| [KDE Connect](https://kdeconnect.kde.org/) / [GSConnect](https://github.com/GSConnect/gnome-shell-extension-gsconnect) | Broad system integration and years of platform work | Keep the full plugin ledger; add real providers with permission/direction tests rather than decorative controls. |
| [LocalSend](https://github.com/localsend/localsend) | Simple account-free sharing, broad distribution and directory sending | Clear first connection, address fallback and selected multi-file queues are implemented. Directories, persistent queues and distribution polish remain gaps. |
| [Syncthing](https://docs.syncthing.net/users/syncing.html) | Block verification/reuse, restart recovery and explicit conflict handling | Alpha verifies whole files and avoids destination replacement. Build durable block manifests/resume and conflict policies before offering sync or backups. |
| [scrcpy](https://github.com/Genymobile/scrcpy) | Mature Android screen/input pipeline and responsiveness | Measure interactive latency against it when implementing screen sessions; preserve Android consent and visibly active control. |
| [Phone Link](https://support.microsoft.com/en-us/windows/apps/phonelink/phone-link-requirements-and-setup) | Familiar Windows phone workflows and system integration | Add useful status, photo/notification integration and capability-specific setup while retaining Linux and PC-to-PC coverage. |
| [RustDesk](https://rustdesk.com/docs/en/client/android/) / [AirDroid](https://www.airdroid.com/personal/) | Established remote access and connection setup | Prototype direct/relay transport using app identity/grants, clear session controls and optional self-hosting. |
| [Join](https://joaoapps.com/join/) | Browser/device routing and automation | Extend the real CLI and later browser integration with explicit destinations and grants. |

The first source review changed implementation priorities: address fallback ships alongside discovery; transfers publish only verified data without replacement; paired peers reconnect with an expected fingerprint; diagnostics redact shared content; Android uses a native lifecycle and permission boundary. These are engineering choices inspired by the review, not comparative superiority claims.

## Repeatable comparison tasks

| Task | Record | Required improvement gate |
| --- | --- | --- |
| Pair two new devices on home Wi-Fi | Completion rate, time, prompts, failure recovery | A user can identify both devices, verify the code and recover from discovery failure. |
| Send a photo, 100 files and a 5 GiB file | Clicks, elapsed time, throughput, memory, battery | Hashes match; UI stays responsive; no unbounded allocation. Alpha queues accept up to 32 selected files; directories and a single 100-file batch remain unsupported. |
| Interrupt Wi-Fi and restart one app | Lost progress, duplicates, reconnect time | No corrupted published file; resumed work must verify retained blocks when resume exists. |
| Receive a duplicate filename | Preservation, naming clarity, user decision | Existing content stays intact. |
| Browse 50,000 photos | First previews, memory, scroll timing | Preview cache bounded; original access separately approved. Currently unsupported. |
| Connect across two networks | Setup steps, direct/relay ratio, trust, revoke behavior | Transport changes preserve app identity and grants. Existing Tailscale addresses only in the alpha. |
| Leave a paired phone idle for eight hours | Baseline-adjusted battery and reconnect reliability | Publish hardware, OS, permissions and network conditions with results. |

Refresh primary sources at each milestone. Install/reference-test tools on dedicated test devices when practical. Record version numbers and failures as well as successes; do not infer speed or battery rankings from architecture or screenshots.

## 13 October pairing and queue review

Rechecked the [KDE Connect feature overview](https://kdeconnect.kde.org/), [LocalSend repository](https://github.com/localsend/localsend) and [LocalSend protocol](https://github.com/localsend/protocol). KDE remains the broader integration baseline; LocalSend's existing distribution, including signed Windows binaries, remains ahead of this unsigned development alpha. Its documented local setup and per-file transfer flow reinforce the need for visible connection addresses, useful network recovery and clear queue results. This is a source review, not a timed comparison.

OneConnect now has verified bounded queues and default-off battery disclosure. The review also prompted direct fixes to our own observed workflow: a picker opened in a launcher directory, desktop instructions referenced an address absent from Settings, and manual pairing could select an unrelated request. Address inventory, process-only picker preferences and exact connection receipts address these specific gaps; physical network usability, QR scanning, directories and signed distribution remain separate gates.
