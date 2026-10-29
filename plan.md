# OneConnect redesign plan

Prepared 26 October 2026 on branch `vs/gifted-pascal-hzfm9o`.

**Implementation status (28 Oct 2026, branch `codex/redesign-plan`):** Phases 0–2 of the [roadmap](#14-roadmap) are implemented with automated checks. The owner waived Phase 2 manual accessibility and participant usability checks on 28 October because participants are unavailable; these checks were not performed or passed. Other outstanding platform checks remain recorded under [Phase 2 progress](#phase-2-progress). Phase 3 is implemented and undergoing device validation; Phases 4–5 are not started. The [feature ledger](docs/FEATURES.md) records what is implemented.

**Decisions confirmed (26 Oct 2026):** skip code comparison after a QR scan; default-on clipboard, media and battery sharing for devices marked "My device"; Activity history kept 7 days by default, encrypted on the device. See [16](#16-decisions-needed-and-risks).

The plan covers the Windows/Linux desktop app (Tauri + React), the Android app (Kotlin + Compose), the shared Rust engine and the device protocol. It responds to four requests:

1. Find confusing interactions, unnecessary steps, inconsistent layouts and weak information hierarchy.
2. Redesign both apps for intuitiveness, ease of use, accessibility and clear feature names.
3. Make changes reach every device instantly. Today a device rename takes minutes to appear on other devices.
4. Cover every KDE Connect feature in a better way, then add more.

The [feature ledger](docs/FEATURES.md) remains the acceptance record for what is actually implemented. This plan proposes changes; it does not mark anything as done.

## Contents

1. [Summary](#1-summary)
2. [What was reviewed](#2-what-was-reviewed)
3. [Audit findings](#3-audit-findings)
4. [Design principles](#4-design-principles)
5. [New structure for desktop and mobile](#5-new-structure-for-desktop-and-mobile)
6. [Redesigned flows](#6-redesigned-flows)
7. [Feature names and copy](#7-feature-names-and-copy)
8. [Visual design system](#8-visual-design-system)
9. [Accessibility](#9-accessibility)
10. [Real-time sync architecture](#10-real-time-sync-architecture)
11. [Features: KDE Connect parity and beyond](#11-features-kde-connect-parity-and-beyond)
12. [Permissions and privacy model](#12-permissions-and-privacy-model)
13. [Platform integration](#13-platform-integration)
14. [Roadmap](#14-roadmap)
15. [How we will measure success](#15-how-we-will-measure-success)
16. [Decisions needed and risks](#16-decisions-needed-and-risks)
17. [Appendix A: change map](#appendix-a-change-map)
18. [Appendix B: sources](#appendix-b-sources)

---

## 1. Summary

### The biggest problems today

| # | Problem | Effect on people |
| --- | --- | --- |
| 1 | The desktop app is organised by feature (Transfers, Clipboard, Inbox, Files, Photos), but every action targets a device. Device details sit in a small modal that puts six permission switches **before** the Send buttons. | People hunt across pages and scroll past settings to do the main job. |
| 2 | Decorative hero art and slogans fill the top of the Devices screen on both platforms. The device list starts below the fold. | The most important content is the hardest to see. |
| 3 | Common jobs take too many steps. Sending the clipboard from desktop takes 5 actions and a page change. Opening a received file on Android takes about 6. | Slow, error-prone, frustrating. |
| 4 | Android's bottom navigation changes meaning when a device is open (app tabs become device tabs). | Disorienting; global Settings and Inbox disappear. |
| 5 | Names differ between platforms, and some are misleading. "Files" and "Photos" mean a copied library, not the device's files. "Media controls" means two different things. Desktop says "Remove trusted device"; Android says "Forget device". | People can't transfer knowledge between apps or trust labels. |
| 6 | Permissions are a flat list of switches with unclear direction ("Share my library", "Media controls"). The other device can't see what it is allowed to do. | Dead-end buttons, unexplained failures, privacy uncertainty. |
| 7 | The desktop has no tray icon, no system notifications and no autostart. The background service keeps running invisibly after the window closes. | Pairing requests, files and texts are missed while the window is closed. |
| 8 | Text is set at 8–11 px in many places. Secondary text on dark cards is 3.90:1 contrast, and input borders are 1.23:1. One in-flight action silently disables or drops every other click. | Hard to read, hard to operate, unreliable feel. |
| 9 | State is polled: desktop UI every 2 s, Android every 0.5–2 s, clipboard every 0.75–1 s, media every 0.5 s. The protocol has no message for a name change. | A rename can take minutes to appear, or never appear until the connection drops. |
| 10 | The desktop service picks a random port on every start. Saved addresses go stale, and reconnection often depends on multicast discovery. | Slow or failed reconnection after restarts. |

### The biggest changes proposed

| # | Change | Section |
| --- | --- | --- |
| 1 | **Device-first structure on both platforms.** A device list leads to a device page with its quick actions, an **Activity** thread (files, text, links and clipboard in one timeline) and a composer you can type into, paste into or drop files on. | [5](#5-new-structure-for-desktop-and-mobile), [6](#6-redesigned-flows) |
| 2 | **Push-based real-time engine.** Revisioned events flow from the Rust engine to the daemon, Tauri and React on desktop, and through JNI to Kotlin on Android. A new protocol message announces profile changes. Target: a rename shows on other devices in under 300 ms (p95, local network). | [10](#10-real-time-sync-architecture) |
| 3 | **One "Add device" flow everywhere.** The QR code is shown immediately; nearby devices get a one-click Add; a typed pairing code replaces IP:port typing; confirmation is a single **Codes match** button. A short "Choose what to share" step follows. | [6.2](#62-add-a-device) |
| 4 | **Permissions written as plain sentences, grouped by direction:** "Pixel 9 can…" and "You can…". Both devices see the same truth. Missing access can be requested with an **Ask** button. | [6.6](#66-device-settings-and-permissions), [12](#12-permissions-and-privacy-model) |
| 5 | **Desktop system integration:** tray menu, native notifications with actions, start at sign-in, drag and drop, file-manager "Send to", a global shortcut and a command palette. | [13.1](#131-desktop-windows-and-linux) |
| 6 | **Android system integration:** Direct Share targets, Quick Settings tiles, notification actions, widgets, tablet and foldable layouts, files saved to Downloads, and the Android 17 local-network permission flow. | [13.2](#132-android) |
| 7 | **One glossary of feature names** shared by both apps, the docs and notifications. | [7](#7-feature-names-and-copy) |
| 8 | **Shared design tokens** with a 12 px minimum text size, contrast-checked colours and WCAG 2.2 AA as the bar. | [8](#8-visual-design-system), [9](#9-accessibility) |
| 9 | **Full KDE Connect parity**: all 31 desktop and 24 Android plugins, mapped to clear user features with a better approach for each. **Plus 28 additions**, including unified activity, store-and-forward sending, photo browsing, phone-as-webcam, proximity lock and guest sharing. | [11](#11-features-kde-connect-parity-and-beyond) |
| 10 | **A phased roadmap.** Phase 0 fixes the rename delay and the worst usability issues first. | [14](#14-roadmap) |

---

## 2. What was reviewed

**Code:** every desktop React source file (`apps/desktop/src`), the Tauri host (`apps/desktop/src-tauri`), every Android Kotlin source file (`apps/android/app/src/main`), the engine (`crates/core`), daemon (`crates/daemon`) and JNI bridge (`crates/android-ffi`).

**Documents:** README, `docs/DESIGN.md`, `docs/ARCHITECTURE.md`, `docs/FEATURES.md`, `docs/IMPLEMENTATION_PLAN.md`, `docs/COMPETITORS.md`, `docs/QR_PAIRING_PLAN.md`, `docs/VALIDATION.md` and the checked-in screenshots.

**Research:**
- KDE Connect's current plugin trees: 31 desktop and 24 Android plugins, unchanged from the repository's audited inventory.
- KDE's 2025–2026 Android releases (1.34–1.37) and the August 2026 Android redesign.
- KDE's userbase feature and troubleshooting pages.
- Microsoft Phone Link (2026), Android 17 **Continue On**, Quick Share's AirDrop compatibility, and Android 17's local network permission.

Sources are listed in [Appendix B](#appendix-b-sources).

**Measurements:** WCAG contrast ratios for every theme token named in this plan were computed with the WCAG 2.x relative-luminance formula.

---

## 3. Audit findings

References use `path:line` at commit `90fa3ae`.

### 3.1 Confusing interactions

**Desktop**

| ID | Where | What confuses people | Fix |
| --- | --- | --- | --- |
| D1 | Device details, `DeviceDetail.tsx:28-37` | A 450 px modal holds a whole device page. It shows battery, then six permission switches in three sections, then the Send actions, then a message form, the raw address and Remove. The main job is at the bottom. | Device page with actions first ([6.1](#61-device-page)) |
| D2 | `App.tsx:103`, `App.tsx:128` | **Send clipboard** in the device modal closes the modal and jumps to the Clipboard page. There you must press **Read clipboard**, check the destination and press **Send clipboard**. | One-click quick action ([6.4](#64-send-text-links-and-clipboard)) |
| D3 | `App.tsx:114` | Typing in the header search box ("Find a device") on any page silently navigates to Devices. | Command palette ([13.1](#131-desktop-windows-and-linux)) |
| D4 | `App.tsx:114` | A round "1" chip in the header looks interactive but does nothing ("Your local device"). | Remove; show "This PC" identity in the sidebar |
| D5 | `App.tsx:61` | Quick Send's **Send to** defaults to the first online device. The dropdown uses a right-pointing chevron. | Device-first sending; never pick a recipient silently |
| D6 | `PairingDialog.tsx:26` | The pairing dialog opens on **Nearby & address**, hiding the QR code. The method switch is two buttons that swap styles instead of tabs. Titles change four times: "Bring your devices together." / "Finding your other screen." / "Make it official." / "This connection ended." | One screen with QR and nearby list together ([6.2](#62-add-a-device)) |
| D7 | `PairingDialog.tsx:100-101` | Desktop needs a checkbox ("I checked. The codes match.") **and then** a button ("Pair devices"). Android uses one **Codes match** button. | One **Codes match** button on both |
| D8 | `use-service.ts:47` | While any action runs, `busy` disables every control in the app. A second action started meanwhile is **silently dropped** (`return undefined`). Switches look dead, and keyboard focus is lost when a focused button becomes disabled. | Per-control pending state ([10.10](#1010-optimistic-ui-and-ownership-rules)) |
| D9 | `use-service.ts`, `DeviceDetail.tsx`, `PairingDialog.tsx` | One global `error` appears simultaneously in the page banner, the device modal and the pairing dialog, even when unrelated. | Errors scoped to the control or flow that caused them |
| D10 | `App.tsx:134` | The rename field shows the current name only as a placeholder, so the field looks empty. It clears after saving, and saving uses an icon-only ✓ button. | Inline edit with the current value filled in ([6.9](#69-app-settings)) |
| D11 | Settings | "Receive folder", "Discovery" and "Reduced motion" look like settings but cannot be changed. | Real controls, or move the status to Help |
| D12 | `Library.tsx:39-50` | Files and Photos are a "library" of **copies**. You add files on one page, then enable **Share my library** for each device in a different modal. Remote photos must be fully downloaded before **Preview**. Paging is **Next page** only, with no way back. | Shared folders and Photos ([6.7](#67-browse-files-and-photos)) |
| D13 | `DeviceDetail.tsx:36` | The message form makes people choose **Text** or **Link** themselves. | Detect links automatically |
| D14 | `App.tsx:36-38`, header | Theme defaults to dark whatever the OS uses. A header toggle duplicates Settings. | Default **Match system**; remove header toggle |
| D15 | `Library.tsx:22` and many buttons | Disabled controls never say why. **Download** is disabled when *your own* "Files and photos" permission for that device is off, with no explanation. | Disabled-with-reason pattern ([8.6](#86-components)) |
| D16 | Inbox | Received links are not clickable. Messages have no Open, Delete or Clear. | Activity item actions ([6.5](#65-receive-and-act)) |
| D17 | Transfers | Received files have no **Open** or **Show in folder**. The receive folder cannot be changed. | [6.5](#65-receive-and-act), [6.9](#69-app-settings) |
| D18 | Whole app | Closing the window leaves the service running with no tray icon, no notifications and no way to quit it. A pairing request that arrives while the window is closed goes unseen. | Tray and notifications ([13.1](#131-desktop-windows-and-linux)) |
| D19 | `components.tsx:11-13` | The device icon is inferred from the OS: every Linux device shows a laptop, every Windows device a monitor. | Devices report their type ([10.4](#104-protocol-v5)) |

**Android**

| ID | Where | What confuses people | Fix |
| --- | --- | --- | --- |
| A1 | `OneConnectScreen.kt:133-146` | The bottom bar switches between app destinations (Devices, Transfers, Inbox, Settings) and device tabs (Device, Files, Photos, Media, Activity). Settings and Inbox vanish while a device is open. | Stable navigation; device page has its own tabs ([5.3](#53-android-phone-tablet-and-foldable)) |
| A2 | Device tabs | **Files** and **Photos** show the copied library, not the device's files. **Activity** (device tab) and **Transfers** (app tab) show overlapping data under different names. | Renamed features ([7](#7-feature-names-and-copy)) |
| A3 | `OneConnectScreen.kt:686-737` | The device overview is one long list. It mixes five action tiles, five switches, loose helper text and Forget. | Quick-action grid plus separate settings screen |
| A4 | Device overview | **Send files** vs **Send photos**, and **Send text** vs **Send clipboard**: four tiles for two jobs. | **Send files** (picker offers photos) and a composer with **Paste** |
| A5 | Devices list | Nearby unpaired devices are mixed into "Your devices". Opening one shows Files, Photos and Media tabs that cannot work. | Separate **Nearby** section with an **Add** button |
| A6 | Received files | Files stay in private app storage. Each one needs **Save a copy** (system folder picker) or Share. The notification says "Open OneConnect to save or share it" and has no action. | Save to Downloads/OneConnect; notification actions ([6.5](#65-receive-and-act)) |
| A7 | Share-sheet dialog | Only online paired devices are listed. Offline devices vanish without explanation, and there are no Direct Share targets. | Direct Share; offline devices shown with **Send later** ([6.3](#63-send-files)) |
| A8 | Settings | The notification permission is requested only from a Settings tile. On Android 13+, pairing, file and text alerts are therefore off by default. | Ask in context during setup ([6.0](#60-first-run)) |
| A9 | `ConnectionService.kt:137` | The persistent notification's **Disconnect** stops everything. Settings calls the same switch "Keep devices connected", and the Devices screen says "Connections are paused" with a **Connect** button. | One name: **Pause** / **Resume** |
| A10 | `OneConnectScreen.kt:564-567` | "Media controls" here means "show the PC's player in Android's media controls". On desktop the same label means "let this phone control my PC". **Xiaomi HyperIsland** appears on every phone. | Distinct names; show Xiaomi options only on HyperOS |
| A11 | Inbox | No timestamps, no Open link, no delete. | Activity items ([6.5](#65-receive-and-act)) |
| A12 | `OneConnectScreen.kt:530-542` | Addresses in Settings are not copyable or shareable. They are re-read every 5 s while the screen is visible. | Copy and QR; event-driven refresh |
| A13 | `ConnectionRepository.kt` (`defaultPhoneName`) | The default name is `Build.MODEL`. On the validation Xiaomi 17 that is "2509FPN0BC", not the name the owner knows. | Use `Settings.Global.DEVICE_NAME` ([6.0](#60-first-run)) |

**Cross-platform**

- Desktop is feature-first; Android is device-first. These are two mental models for one product.
- Pairing confirmation differs: a checkbox plus a button on desktop, one button on Android.
- Address examples differ: `192.168.1.20:53317` on desktop (53317 is LocalSend's port) and `192.168.1.5:45454` on Android.
- Name length limits differ: 64 characters in both UIs, but the engine accepts 80 bytes.
- The desktop default name is "My computer" (`apps/desktop/src-tauri/src/main.rs:176-177`) rather than the computer's own name.

### 3.2 Unnecessary steps

Counts are clicks or taps after the app is open. The system picker counts as one step.

| Task | Desktop today | Android today | Target (both) |
| --- | --- | --- | --- |
| Send clipboard to a device | Card → scroll → **Send clipboard** (page change) → **Read clipboard** → **Send clipboard**: **5** | Device → **Send clipboard** → **Send**: **3** | **1**: quick action on the device row, tray menu, global shortcut or Quick Settings tile |
| Send files | Card → **Send files** → picker: **3**. Or Quick Send select → **Choose files** → picker: **3**, with a wrong-recipient risk | Device → **Send files** → picker: **3** | **0–2**: drop on a device; **Send files** → picker; Direct Share target in the share sheet |
| Send a link | Card → scroll → **Link** tab → paste → **Send link**: **4 + paste** | Device → **Send text** → paste → **Send**: **3 + paste** | **1–2**: paste into the composer, press Enter (link detected); or browser/share sheet → device |
| Open a received file | No action; open the folder yourself | Notification → app → Transfers → **Save or share** → **Save a copy** → folder → **Save**: **6** | **1**: notification **Open**; files land in Downloads/OneConnect |
| Pair phone and PC | **Pair a device** → **Show a pairing code** → scan → tick checkbox → **Pair devices** (desktop 4) + **Codes match** (phone) | **Add** → **Scan a code** → scan → **Codes match** | Desktop **Add device** (QR already showing) → scan → confirm: **2 per device** |
| Let the phone browse PC files | Files → **Add files** (copies made) → Devices → card → **Share my library**; phone: device → Files: **5+** | Similar, plus **Refresh** | **2–3**: device settings → "Pixel 9 can browse" → **Choose folders**; or tick it in the post-pairing step |
| See the phone's battery on the PC | Phone: device → scroll → **Share my battery** | — | **0**: on by default for "My device" in the post-pairing step |
| Find which device sent a text | Read the small sender line on each card | Same | The text sits in that device's Activity thread |

### 3.3 Inconsistent layouts and names

**Layouts**

- Desktop pages use five templates:
  - Devices and Transfers: two columns with a 272 px right rail whose content changes per page.
  - Clipboard: a two-column grid with an info panel.
  - Inbox: one 920 px column with a two-column card grid.
  - Files and Photos: one panel.
  - Settings: a two-column panel grid.
- The pairing dialog and the whole device page share the same 450 px modal.
- Android pages use different paddings (24 dp list vs 20 dp column plus grid in `DevicePages.kt`) and corner radii (18, 22, 24, 28 dp).
- Similar Android actions are drawn four ways: `ActionTile`, `OutlinedButton`, `Button` and `TextButton`.
- Help appears in three places on desktop (sidebar, footer and connection guide), and its position varies.

**Names** (desktop vs Android today, and the proposal)

| Concept | Desktop today | Android today | Proposed everywhere |
| --- | --- | --- | --- |
| Start pairing | Pair a device / Connect another device / Make your first connection | Add a device | **Add device** |
| Confirm code | I checked. The codes match. + Pair devices | Codes match | **Codes match** |
| Remove trust | Remove trusted device / Remove device | Forget device | **Forget device** |
| History | Transfers / Recently moved / Inbox / Received messages | Transfers / Inbox / Activity (device tab) | **Activity** |
| Battery disclosure | Battery level | Share my battery | **See your battery** (permission sentence, [12](#12-permissions-and-privacy-model)) |
| Library | Files, Photos, Share my library | Files, Photos, Share my library | **Shared folders** (yours), **Browse files** and **Photos** (theirs) |
| PC media | Media controls (= let them control this PC) | Media (tab), Media controls (= notification option) | **Media** (feature); permission "**Control your media and volume**"; notification option "**Show in media controls**" |
| Service state | (none) | Keep devices connected / Disconnect / Connections are paused / Connect | **Pause connections** / **Resume** |
| Local device | My computer / This computer / Your space / "1" chip | This phone / Android phone | **This PC** / **This phone** plus its real name |

### 3.4 Information hierarchy

1. **Desktop Devices page order:** heading block (eyebrow + H1 + description + **Pair a device**), banners, a decorative hero panel 260–305 px tall, then "Your devices", then "Recently moved". The right rail shows Quick Send, a three-step "Get connected" guide (even when devices are already paired) and a privacy note. In the default window, the device list starts about 610 px from the top, two-thirds of the way down (`docs/images/windows-dark.jpg`).
2. **The page name repeats up to four times:** breadcrumb ("Your space › Devices"), eyebrow ("DEVICES"), H1 ("Your devices") and section heading ("Your devices 02").
3. **Pairing is promoted four times on desktop Devices:** header button, hero link, empty-state `+` button and the "Pair your devices" guide card. The header button also sits on Transfers, Inbox, Clipboard, Files, Photos and Settings.
4. **Transfers leads with vanity numbers** ("Files delivered", "Moved between devices") above the list people came for.
5. **Android Devices** shows an eyebrow, a 42 sp title, a description and a 206 dp orbit animation before any device (`OneConnectScreen.kt:303-319`). **Add a device** sits at the end of the list.
6. **Device pages put settings before actions** (desktop) or interleave them (Android).
7. **Neither UI shows "last seen"** although every peer carries `lastSeen`. Offline devices give no reason and no next step.
8. **Settings presents explanatory copy as content.** "Connections & trust" and "Private by design" are text, while real preferences (receive folder, start at sign-in, notifications) are missing.

### 3.5 Accessibility findings

Ratios are WCAG 2.x contrast ratios computed for this plan.

| Finding | Evidence | WCAG 2.2 |
| --- | --- | --- |
| Text set at 7–11 px | `.scene-caption`, `.keyboard-hint` and `.small-pill` 8 px (`.keyboard-hint` 7 px at ≤1150 px). `.pill` 9 px (7 px in the hero at ≤1150 px). Device state, card footer, transfer meta, sharing notes, section labels, footer and build label 10 px. Much more at 11 px (`styles.css`). | Readability (1.4.4 support) |
| Dark-theme secondary text too faint | `--subtle #71817d`: **3.90:1** on cards, 4.35:1 on the sidebar | 1.4.3 (needs 4.5:1) |
| Light-theme secondary text too faint | `--subtle #6a7971` on page background: **4.25:1** | 1.4.3 |
| Light-theme lime text | `--lime #659219` on white: **3.70:1** | 1.4.3 for small text |
| Input and switch borders nearly invisible | Desktop border **1.23:1** (dark) / **1.29:1** (light). Android switch outline **1.57:1** (dark) / **1.44:1** (light). | 1.4.11 (needs 3:1) |
| Focus lost during actions | A global `busy` state disables the focused button, so focus drops to `<body>` | 2.4.3, 2.4.7 |
| No reflow at zoom | `body { min-width: 760px }`; window minimum 800 × 640. At 200% zoom on a 1366 px screen the page scrolls sideways. | 1.4.10 |
| Windows High Contrast not handled | Custom switches and status dots rely on background colours; no `forced-colors` styles | 1.4.11 |
| Dialog names are slogans | "Make it official.", "Help goes a long way." are announced as dialog names | 2.4.6 |
| No live announcements | Incoming files, texts and pairing requests are not announced; transfer progress has no live text | 4.1.3 |
| No in-app reduced-motion control on desktop | Android has one; desktop follows only the OS | Consistency |
| Android nav labels shrunk | Forced to 11 sp; the 42 sp title and 206 dp art push content off-screen at 200% font scale | 1.4.4, 1.4.10 |
| Drag and drop not available at all | — (a future drag target needs a button alternative) | 2.5.7 |

### 3.6 Why a rename takes minutes: root causes

This is the full chain behind "I changed my device name and it took a few minutes to update on the other devices".

1. **No message carries the change.** `rename_local` (`crates/core/src/lib.rs:811-836`) writes `name.txt`, updates the local snapshot and re-registers the mDNS record. It sends nothing on open connections; the protocol (`crates/core/src/protocol.rs`) carries a name only in `Hello`, at connection start.
2. **Discovery ignores names of known devices.** The mDNS handler (`lib.rs:2273-2313`) updates only `address` and `last_seen`, and only for offline devices (`lib.rs:2296`). The new name arrives only with the next `Hello`.
3. **A new `Hello` needs a reconnect.** Heartbeats run every 25 s and a silent connection times out after 75 s (`lib.rs:1514`, `lib.rs:1565`). The reconnect loop runs every 5 s, and only the device with the lower identity dials (`lib.rs:2322`, `lib.rs:2341`). The "few minutes" you saw was most likely the time until something dropped the connection, for example the phone going idle. A connection that never drops never updates the name.
4. **The new name is never saved on the peer.** The trust record (`trusted.json`) is written with the name at pairing time (`lib.rs:1071`) and never updated. After a restart, the old name comes back until the next reconnect.
5. **The UIs poll.** Desktop re-reads the whole snapshot every 2 s and stops while hidden (`apps/desktop/src/use-service.ts:40`). Android's service loop re-reads it every 0.5–2 s (`ConnectionService.kt:110`).
6. **Each desktop poll is expensive.** Every request builds a new Tokio runtime and a new pipe connection (`crates/daemon/src/lib.rs:57`), and serialises the full snapshot, including up to 200 messages of history.
7. **The desktop port changes on every start.** The default is port 0 (`crates/core/src/models.rs:21`) and the host never passes `--port`. Saved peer addresses go stale. When the other device is the one that dials (it has the lower identity), reconnection waits for mDNS. That fails on networks that block multicast. KDE Connect's Android app turned mDNS off by default in 1.34.

The same chain delays every other cross-device change: permission changes, library contents, offline status and media state.

Polling also adds delay inside each device:

- The desktop clipboard loop wakes every 750 ms and clones the whole engine snapshot each time, even when no device uses clipboard features. An incoming clipboard waits up to 750 ms before it is applied (`crates/daemon/src/clipboard.rs:17`).
- The media loop wakes every 500 ms, also cloning the snapshot. A **Pause** sent from the phone waits up to 500 ms before it reaches the player (`crates/daemon/src/media.rs:6`).
- While media sharing is on, Linux runs six `playerctl` processes for every read, once a second (`media.rs:167-191`).

---

## 4. Design principles

1. **Device first.** Every action is about a device, so the device is the home of every action. Global views (Activity, Settings) are secondary.
2. **Do it where you already are.** Actions are reachable from the device row, tray, share sheet, notifications, Quick Settings, drag and drop and the keyboard, not only from inside the app.
3. **One name per thing, everywhere.** The glossary in [7](#7-feature-names-and-copy) is binding for both apps, notifications and docs.
4. **Say who can do what.** Permissions are sentences with a subject and an object ("Pixel 9 can browse your shared folders"). Both devices show the same truth.
5. **State is truthful and instant.** No polling lag, no stale names. Every offline state explains why and what to do.
6. **Quiet by default.** No slogans, no decorative heroes on working screens. Motion only for feedback, progress and orientation.
7. **Accessible by construction.** Contrast-checked tokens, a 12 px minimum, full keyboard and screen-reader support, and reflow at 200%.
8. **Safe defaults, low friction.** One explicit "Choose what to share" moment at pairing replaces hunting for switches later. Sensitive access always needs a separate, explicit opt-in.

---

## 5. New structure for desktop and mobile

### 5.1 Mental model

> **Your devices are like conversations.** Pick a device, see everything you have exchanged with it, and send something new. Settings for that device sit behind its gear icon.

This one model works with mouse, touch, keyboard and screen reader on both platforms. It also absorbs today's Transfers, Inbox and Clipboard pages.

| Level | Desktop | Android |
| --- | --- | --- |
| 1. Home | Sidebar device list + selected device | **Devices** tab: device cards |
| 2. Device | Device page: header, quick actions, tabs (Activity, Browse files, Photos, Media, Messages, Notifications, available ones only) | Pushed device screen: header, quick-action grid, sections, Activity |
| 3. Device settings | Gear → permissions in two directions, connection details, Forget | Gear → same |
| Global | **Activity** (all devices) and **Settings** at the bottom of the sidebar | **Activity** and **Settings** bottom tabs |

### 5.2 Desktop layout

**Expanded window (≥ 1100 px):**

```
┌───────────────────────────────────────────────────────────────────────────────┐
│ ◉ OneConnect                     [ Search devices, actions, settings   Ctrl K ]│
├────────────────────────┬──────────────────────────────────────────────────────┤
│ THIS PC                │  📱 Pixel 9                                        ⚙ │
│ Thomas's ThinkPad   ✎  │  Connected · Wi‑Fi · 4 ms     🔋 78% ⚡   📶 Good     │
│                        │  [⇪ Send files] [📋 Send clipboard] [🔔 Ring] [⋯ More]│
│ DEVICES           [+]  │  Activity · Browse files · Photos · Media · Messages │
│ ● Pixel 9     78% ⚡ 2 │ ───────────────────────────────────────────────────── │
│ ● Work laptop          │  Today                                               │
│ ○ Tablet   2 h ago     │  ↑ report.pdf · 2.1 MB · Delivered   [Show in folder]│
│                        │  ↓ "Meeting moved to 4"              [Copy]          │
│ NEARBY                 │  ↓ example.com/recipe                [Open] [Copy]   │
│ ◌ Living room PC [Add] │  ↓ IMG_2041.jpg ▣ · Saved            [Open] [Folder] │
│                        │                                                      │
│                        │  ┌────────────────────────────────────────────────┐  │
│ ───────────────        │  │ Type a message or link, or drop files here…    │  │
│ ⟲ Activity             │  │ [📎 Files] [📋 Paste]                [Send ⏎] │  │
│ ⚙ Settings  ? Help     │  └────────────────────────────────────────────────┘  │
└────────────────────────┴──────────────────────────────────────────────────────┘
```

- **Sidebar (280 px):**
  - "This PC" identity, with an inline rename pencil.
  - Device list with status dot, battery and unread count; hovering or focusing a row reveals quick actions.
  - **Nearby** devices with an **Add** button.
  - Activity, Settings and Help, always in the same place (WCAG 3.2.6).
- **Content column:** maximum width about 880 px for readable line lengths. An optional right **inspector** (320 px) opens for a file preview or connection details.
- **Header:** device-scoped. The page title *is* the device name. No breadcrumb or eyebrow.
- **One primary action per screen.** The pairing button lives only in the sidebar `+` and the empty state.

**Responsive behaviour**

| Width | Layout |
| --- | --- |
| ≥ 1100 px | Sidebar 280 px + content + optional inspector |
| 760–1099 px | Sidebar 240 px + content; the inspector becomes an overlay |
| 560–759 px | **Single pane**: device list, or device page with a Back button. Tabs scroll horizontally. |
| Window | Default 1100 × 720 (today 1320 × 900 is too large for 1366 × 768 laptops). Minimum 560 × 480. Remove `body { min-width: 760px }`. |

A **density** setting (Comfortable or Compact) changes row heights and padding, not text size.

**Empty state (no devices):** one centred card replaces the hero, guide card and Quick Send card.

```
          No devices yet
  Add a phone or computer to send files,
  share your clipboard, control media and more.
             [ + Add device ]
   OneConnect works on your own network. No account needed.
```

### 5.3 Android: phone, tablet and foldable

**Phone**

```
Devices tab                              Device screen (pushed)
┌──────────────────────────────┐         ┌──────────────────────────────┐
│ OneConnect                 ⋮ │         │ ←  Thomas's ThinkPad       ⚙ │
│ This phone · Pixel 9       ✎ │         │ Connected · Wi‑Fi · 🔋 54%   │
│                              │         │ ┌────────┬────────┬────────┐ │
│ ┌──────────────────────────┐ │         │ │ ⇪ Send │ 📋 Send│ 🖱 Touch-│ │
│ │ 💻 Thomas's ThinkPad     │ │         │ │  files │  clip. │   pad  │ │
│ │ Connected · 54%          │ │         │ ├────────┼────────┼────────┤ │
│ │ [⇪ Send] [📋 Clipboard] ⋯│ │         │ │ ▶ Media│ 🔔 Ring│ ⋯ More │ │
│ └──────────────────────────┘ │         │ └────────┴────────┴────────┘ │
│ ┌──────────────────────────┐ │         │ Now playing · Spotify ⏯ ⏭   │
│ │ 🖥 Work laptop            │ │         │ Activity                     │
│ │ Offline · seen 2 h ago   │ │         │  ↓ report.pdf      [Open]    │
│ └──────────────────────────┘ │         │  ↑ "Meeting moved to 4"      │
│ Nearby                       │         │ ┌──────────────────────────┐ │
│  📱 Mum's phone      [Add]   │         │ │ Message or link…  📎  ➤  │ │
│                 [＋ Add device]│        │ └──────────────────────────┘ │
├──────────────────────────────┤         └──────────────────────────────┘
│  Devices   Activity  Settings│
└──────────────────────────────┘
```

- **Bottom navigation** has three fixed destinations: Devices, Activity and Settings. It never changes meaning. The device screen is pushed on top with a Back arrow and predictive back.
- **Quick-action grid** sits at thumb height. It shows only actions both devices support and allow, and can be customised (long-press **Edit actions**). KDE's August 2026 Android redesign moved the same way, with shortcut cards and controls grouped near the bottom.
- **Extended FAB** "＋ Add device" sits bottom right on Devices.
- **Nearby** devices are a separate section with **Add**, never mixed with your devices.

**Tablet and foldable** (Material 3 adaptive):

- **Medium width:** a navigation rail replaces the bottom bar.
- **Expanded width:** list-detail panes, devices left and the device page right, matching desktop.
- Use `NavigationSuiteScaffold` and `ListDetailPaneScaffold`.

### 5.4 Navigation map and deep links

```
Devices ─┬─ Device ─┬─ Activity (default)
         │          ├─ Browse files ─ folder ─ file preview
         │          ├─ Photos ─ album ─ photo viewer
         │          ├─ Media
         │          ├─ Messages ─ conversation          (phones, when allowed)
         │          ├─ Notifications                    (phones, when allowed)
         │          └─ ⚙ Device settings ─ permissions, connection, Forget
         ├─ Add device (sheet or dialog)
         └─ Nearby device → Add
Activity (all devices, filters)
Settings ─ sections in 6.9
```

Deep links `oneconnect://device/<id>[/activity|/files|/settings]` and `oneconnect://activity/<item>` let notifications, the tray, widgets and Quick Settings tiles open the exact screen.

---

## 6. Redesigned flows

### 6.0 First run

**Desktop.** One screen with two settings (plus a network check on Windows), then straight into Add device.

1. **Name this PC.** Prefilled with the computer's own friendly name: the Linux pretty hostname, or the Windows computer name tidied up, e.g. "Thomas's ThinkPad". It is never "My computer".
2. **Start OneConnect when I sign in.** On by default; runs the tray only, with no window ([13.1](#131-desktop-windows-and-linux)).
3. **Windows only: network check.** If the active network profile is *Public*, explain that other devices can't find this PC and offer **Allow on private networks**. The installer adds the firewall rule.
4. **Add your first device** opens with the QR code already showing.

**Android.** At most three screens, each skippable, with a recovery path in Settings.

1. **Name this phone.** Prefilled from `Settings.Global.DEVICE_NAME` (the name the owner set in system settings), not `Build.MODEL`.
2. **Find your devices.** One explanation screen and two clear grants:
   - **Nearby devices** (local network access): required on Android 17 for apps targeting API 37 (`ACCESS_LOCAL_NETWORK`, in the Nearby devices group). Discovery, incoming connections and direct LAN connections all need it.
   - **Notifications**: needed so arriving files, texts and pairing requests are noticed.
3. **Add a device** opens the scanner.

If a grant is denied, Settings › Privacy shows its status with a **Fix** button (system settings deep link).

- Without **Nearby devices**, local connections cannot work, and the app says so plainly instead of failing silently. Remote connections (Phase 5) will not need it.
- Without **Notifications**, everything works, but arrivals are visible only inside the app.
- When Android blocks a request after previous denials, follow its documented "reset counter" guidance.

### 6.1 Device page

**Header:** device type icon, name, status line and quick actions.

| Status line examples | When |
| --- | --- |
| Connected · Wi‑Fi · 4 ms | Live session, round-trip time from Test connection |
| Connected · Tailscale | Session over a tailnet address |
| Connecting… | Dial in progress |
| Paused on Pixel 9 | Peer sent `Bye{paused}` ([10.4](#104-protocol-v5)) |
| Asleep · seen 5 min ago | Peer sent `Bye{sleep}` |
| Offline · seen 2 h ago | No session; time from persisted `lastSeen` |

**Quick actions** are ranked per device type and shown only when both sides support and allow them. **More** (⋯) holds the rest.

| From desktop to a phone | From a phone to a PC |
| --- | --- |
| Send files · Send clipboard · Ring · More: Browse files, Photos, Messages, Notifications, Media, Test connection | Send files · Send clipboard · Touchpad · Media · More: Ring, Lock, Quick actions, Presenter, Keep awake, Browse files |

**Tabs on desktop / sections on Android:** **Activity** (default), then Browse files, Photos, Media, Messages and Notifications when available. A feature that exists but is not allowed appears **once**, as a short row: "Browse files — Pixel 9 hasn't shared any folders. **Ask Pixel 9**." It never shows as a disabled tab.

**Offline device page:** stays fully browsable, showing Activity and last-known battery with its age. A **Can't reach Pixel 9** card lists likely causes with actions:

- **Try again.**
- **Is OneConnect running on Pixel 9?** "Its last message said it was paused."
- **Are you on the same network?**
- **Open connection help** runs the connection checks ([6.8](#68-errors-offline-and-troubleshooting)).
- **Send later**: the composer stays enabled ([6.3](#63-send-files)).

### 6.2 Add a device

**Desktop dialog: one screen, all methods visible.**

```
┌ Add a device ───────────────────────────────────────────────── ✕ ┐
│ ┌───────────────┐  Scan with your phone                          │
│ │ ▄▄▄ ▄  ▄ ▄▄▄ │  Open OneConnect on your phone, choose          │
│ │ █▄█ ▀▄▀▄ █▄█ │  Add device › Scan code, and point it here.     │
│ │ ▄▄▄ ▀ ▄▀ ▄▄▄ │  Works once. Refreshes automatically.           │
│ └───────────────┘                                                │
│ Nearby                                             ◌ Looking…   │
│   📱 Pixel 9 · Android                                 [ Add ]   │
│   💻 Work laptop · Windows                             [ Add ]   │
│ Other ways ▾                                                     │
│   Enter a pairing code from the other device                     │
│   Connect by address (IP, host name or Tailscale name)           │
└──────────────────────────────────────────────────────────────────┘
```

**Android sheet:** **Scan code** (large, first), **Show my code** (new: lets phones pair with phones, and with PCs that have a camera later), **Nearby** list with **Add**, then **Other ways** (enter a pairing code, connect by address).

**Rules**

- **The QR renews silently** before it expires. The visible "Expires in 1:23" countdown pressure goes away; QR modules still stay still.
- **Nearby → Add** sends a pairing request. Both screens move to **Check the code**.
- **Check the code** (both devices):

  ```
  Check the code
  Pixel 9 should show the same code.
       48213  90557
  [ Cancel ]                         [ Codes match ]
  ```

  One button. The "Waiting for Pixel 9…" state shows on whichever device confirms first. Keep the current 10-digit code for nearby and address pairing: it is derived from the TLS session without a commitment, so shortening it would make a man-in-the-middle search practical.
- **After a QR scan, skip the comparison.** The QR already authenticates both sides: the scanner pins the issuer's certificate fingerprint, and the issuer verifies a one-time 256-bit secret only a viewer of its screen could know. Replace the comparison with one tap on the device that showed the code: "**Add Pixel 9 (Android phone)?** [Not now] [Add]". This saves two steps, and the PC owner still approves the named device. If someone else photographs and uses the code first, the owner's own scan fails with "This code was already used", which is a visible warning. *Decided: adopt; security review of the implementation required* ([16](#16-decisions-needed-and-risks)).
- **Enter a pairing code** is new: a 6-digit code typed on the other device, authenticated with a PAKE (CPace or SPAKE2) bound to the TLS exporter. It replaces IP:port typing for PC↔PC pairing without a camera. With a PAKE an attacker gets one online guess per attempt (1 in 1,000,000), and attempts are rate-limited, so 6 digits is enough.
- **Connect by address** accepts `IP`, `IP:port`, a host name or a Tailscale MagicDNS name. The default port is filled in ([10.6](#106-discovery-presence-and-reconnection)). Recent addresses are remembered (WCAG 3.3.7).

**Then: "Choose what to share with Pixel 9".** This is a single step that replaces hunting for switches later.

```
Is Pixel 9 your device?
 (●) Yes, it's mine        ( ) It belongs to someone else

Pixel 9 can:                                        (recommended for your device)
 [✓] Send you files and text
 [✓] See your battery
 [✓] Use your clipboard (Pixel 9 turns this on too)
 [✓] Control your media and volume
 [✓] Ring this PC
 [ ] Browse your shared folders      Choose folders…
 [ ] See your notifications          (needs a separate step on the phone)
                                                  [ Done ]
```

- Pre-checked items depend on the answer and on what both devices support ([12](#12-permissions-and-privacy-model)).
- "It belongs to someone else" pre-checks only **Send you files and text**, set to **Ask each time**.
- Sensitive features such as notifications, messages and input control are listed unchecked, with a note that they need their own step.
- Everything can be changed later in device settings.

### 6.3 Send files

**Ways in:**

- **Drop** files or folders on a device in the sidebar, on the device page or on the composer. The overlay reads "Drop to send to Pixel 9".
- **Send files** quick action, `Ctrl+O` or the composer's 📎.
- **Tray menu** › Pixel 9 › **Send files…**
- **File manager** "Send to OneConnect" ([13.1](#131-desktop-windows-and-linux)).
- **Android share sheet:** each device appears as a **Direct Share** target. Choosing OneConnect itself opens a device picker that lists offline devices too.

**Progress and results live in the Activity thread**, never on a separate page:

| State | Example text |
| --- | --- |
| Preparing | Preparing report.pdf… |
| Waiting | Waiting for Pixel 9 to connect · **Send later** queued |
| Sending | 45% · 12 MB of 26 MB · about 8 s left · [Pause] [Cancel] |
| Delivered | Delivered · [Show in folder] (sender) |
| Saved | Saved to Downloads/OneConnect · [Open] [Show in folder] (receiver) |
| Failed | Couldn't send: Pixel 9 is out of space · [Retry] |

**Improvements over today:**

- **Folders** keep their structure.
- **Pause and resume**, plus resume after a restart, using block manifests (already planned in the ledger).
- **Send later:** items for an offline device queue and send automatically when it connects, then expire after 7 days. This removes today's "Connect an online device to send" dead end.
- **Send to several devices** at once.
- **Ask before receiving** for devices marked "someone else's". The receiver sees "Pixel 9 wants to send report.pdf (2 MB) — **Accept** / **Decline**". The protocol already has an offer/accept handshake.
- **Raise the 32-file limit.** The queue already sends one file at a time. Batches show as one Activity item ("12 files · 340 MB"), expandable.

### 6.4 Send text, links and clipboard

- **One composer per device.**
  - On desktop, **Enter** sends and **Shift+Enter** adds a new line; Android has a send button.
  - A message that is just a URL is shown as a link chip, and the button reads **Send link**.
  - No Text/Link tabs; no network fetch for previews (privacy).
  - **Paste** inserts the current clipboard text after an explicit click.
- **Send clipboard** quick action sends the current clipboard in one click: no page change, no read step. It appears in four places: device row, tray menu, global shortcut `Ctrl+Shift+V` (configurable), and the Android Quick Settings tile.
- **Shared clipboard** (automatic, both ways) is a device permission. When both devices turn it on, copies flow silently. Activity shows them as one collapsible line ("Clipboard · 5 updates"), with an option to hide them.
- **Open links on Pixel 9** is a per-device option for links you send. Off by default; when on, links open in the receiver's browser immediately (KDE's share plugin behaviour, but opt-in).
- **Delivery receipts:** "Sent → Delivered → Copied/Opened", using a new `delivered` message ([10.4](#104-protocol-v5)).

### 6.5 Receive and act

| Item | Notification (desktop and Android) | In Activity |
| --- | --- | --- |
| File | "report.pdf from Pixel 9" · [Open] [Show in folder] (Android: [Open] [Share]) | Thumbnail for images; Open, Show in folder, Share, Remove from list |
| Text | "Pixel 9: Meeting moved to 4" · [Copy] | Copy |
| Link | "Pixel 9 sent a link: example.com" · [Open] [Copy] | Open, Copy |
| Pairing request | "Work laptop wants to connect" · [Review] | — |
| Ask before receiving | "Pixel 9 wants to send 3 files (12 MB)" · [Accept] [Decline] | Pending item |

**Where received files go**

- **Desktop:** Downloads/OneConnect by default, with a changeable folder and optional per-device subfolders.
- **Android:** Downloads/OneConnect via MediaStore (Android 10+, no storage permission needed), so files open in any app. A **Keep received files private** option keeps today's behaviour, where **Save a copy** is needed.

**Activity history**

- Kept across restarts. Today history is memory-only and capped at 200 items.
- Retention setting: Until restart / **7 days** (default) / 30 days.
- Clipboard items are not stored unless clipboard history is on.
- Stored encrypted with the platform key store: DPAPI on Windows, Secret Service on Linux, Keystore on Android.

### 6.6 Device settings and permissions

The gear on the device page opens one screen with five sections. These replace the current headings "Allow from this device", "Share from this device" and "Device tools", whose direction people misread.

1. **About this device**
   - Their name, set on that device, read-only.
   - **Nickname**, your own label, local only, e.g. "Mum's phone".
   - Type icon and "Added 12 Oct 2026".
2. **Pixel 9 can** (everything this device allows; you control it here)
   - Send you files — [Accept automatically ▾ | Ask each time | Don't allow]
   - Send you text and links · ☐ Open links automatically
   - See your battery
   - Use your clipboard *(works when Pixel 9 turns it on too — it's on there ✓)*
   - Control your media and volume
   - Ring this PC
   - Browse your shared folders — **Choose folders…** (lists the folders)
   - See your notifications *(Sensitive)*
   - Control your mouse and keyboard *(Sensitive)*
   - Run quick actions — **Choose actions…** *(Sensitive)*
3. **You can** (read-only mirror of what Pixel 9 allows you, controlled on Pixel 9). Each missing item has **Ask Pixel 9**, which sends a request the owner can approve from a notification ([12](#12-permissions-and-privacy-model)).
4. **Connection:**
   - Status, path (Wi‑Fi, Tailscale or relay), known addresses and port, and round-trip time.
   - **Test connection** (KDE's Ping, improved: it measures latency and path).
   - Alerts from this device: All / Important only / Off.
5. **Forget device:** "Forget Pixel 9? It won't be able to connect or send you anything until you add it again." [Cancel] [Forget].

**Switch behaviour**

- Switches apply instantly: optimistic, then confirmed within 300 ms.
- If a change fails, the switch reverts with a short inline message next to it.
- A pending indicator appears only after 300 ms.
- Sensitive features show the OS permission they need and a **Fix** link when it is missing.

### 6.7 Browse files and photos

Replaces today's copied "library".

- **Shared folders:** you choose folders, not copies. Desktop uses real paths. Android uses Storage Access Framework tree URIs with persisted grants. Nothing is duplicated on disk.
- **Browse files** on another device:
  - Breadcrumb navigation and list or grid view.
  - Thumbnails streamed on demand.
  - Open (download to a temporary location, then open), Download, and upload into a shared folder when the owner allows "**Add files to your shared folders**".
  - Paging is infinite scroll with a bounded window, replacing **Next page**.
- **Photos**, a separate permission:
  - The owner shares the whole camera roll (Android: full media access) or selected albums (photo picker).
  - Thumbnails are generated on the phone at about 256 px and streamed; originals download only on request.
  - On desktop, drag a photo out to a folder or app.
  - A **Recent photos** strip appears on the phone's device page on PC.
- This brings KDE's `sftp` browsing in, but scoped to chosen folders, with previews and without exposing the whole storage.

### 6.8 Errors, offline and troubleshooting

- **Errors say what happened and what to do**, near the control that caused them. For example: "Couldn't send report.pdf — Pixel 9 ran out of space. Free some space on Pixel 9, then Retry."
- **Banners only for app-wide problems** ("The connection service stopped. [Restart]").
- **Connection help** (Settings › Help, and from any offline device) runs real checks and explains each result in plain words:
  - Windows network profile (Public vs Private) and the firewall rule.
  - Whether multicast discovery works on this network.
  - Whether the port is reachable from the other device, via **Test connection** with a peer that is still reachable over another path.
  - Wi‑Fi client isolation (inferred when discovery fails and direct connection times out).
  - VPN or Tailscale presence.
  - Android: battery optimisation, background restrictions (OEM-specific guidance) and the local network permission.

### 6.9 App settings

The same sections, in the same order, on both platforms (WCAG 3.2.6 consistent help).

| Section | Contents |
| --- | --- |
| **This PC / This phone** | Name (inline edit, current value filled in, Enter to save, live preview of how others see it); device type; **Let nearby devices find this PC** |
| **Connections** | Pause connections; start at sign-in (desktop) / keep connected while idle (Android, with battery-optimisation guidance); network and addresses (copy, show as QR); port; remote connections (later); Bluetooth (later) |
| **Received files** | Save to (folder picker, **Open folder**); per-device subfolders; ask before receiving from devices that aren't yours; Android: keep private option |
| **Notifications** | Which events alert; hide content on the lock screen; per-device overrides link |
| **Clipboard** | Clipboard history (off by default; retention); include images; skip content marked sensitive (password managers) |
| **Appearance** | Theme: **Match system** (default) / Light / Dark; Motion: **Match system** / Reduced / Full (desktop gains this); Text size (desktop: 90–150%); Density (desktop) |
| **Privacy** | Access overview per device; access history ([12](#12-permissions-and-privacy-model)); OS permission status with **Fix**; **Pause all sharing** |
| **Shortcuts** | Desktop: global shortcuts. Android: how to add Quick Settings tiles and widgets |
| **Help** | Connection help, keyboard shortcuts, diagnostics export (redacted), documentation |
| **About** | Version, updates, licences |

---

## 7. Feature names and copy

### 7.1 Naming rules

1. **Verbs for actions, nouns for places.** "Send files" is an action; "Activity" is a place.
2. **Name the outcome, not the technology.** Never show "MPRIS", "SFTP", "ping", "digitizer", "plugin" or "mDNS" in the UI.
3. **Permissions are sentences with a subject:** "Pixel 9 can see your battery."
4. **Use the device's name instead of "the other device"** wherever it is known.
5. **Sentence case and plain words.** No slogans, no exclamation marks, no "magic".
6. **One term per concept**, from the glossary. Synonyms are bugs.
7. **Numbers carry units and use ICU plurals** ("1 file", "3 files") through a shared strings file ([8.7](#87-shared-tokens-and-strings)).

### 7.2 Glossary

| Name | Meaning | Replaces |
| --- | --- | --- |
| **Add device** | Start pairing | Pair a device, Connect another device, Make your first connection |
| **Codes match** | Confirm a pairing code | I checked. The codes match. + Pair devices |
| **Forget device** | Remove trust | Remove trusted device, Remove device, Unpair |
| **Connected / Connecting… / Paused / Asleep / Offline** | Device status | Online, Ready to connect, Not connected, Trusted connection |
| **Nearby** | Discovered, not yet added | Nearby devices, Ready to pair |
| **This PC / This phone** | The local device | My computer, This computer, Your space |
| **Nickname** | Your private label for someone else's device | — |
| **Activity** | Everything sent and received | Transfers, Inbox, Recently moved, Received messages |
| **Send files** | Send files or folders | Quick send, Choose files, Send photos |
| **Send later** | Queue for an offline device | — |
| **Send clipboard** | Send the current clipboard once | Set … clipboard |
| **Shared clipboard** | Automatic clipboard both ways | Synced clipboard |
| **Clipboard history** | Optional list of recent clips | — |
| **Shared folders** | Folders you let others browse | Shared library, Share my library, Add files |
| **Browse files** | Browse another device's shared folders | Files (library tab) |
| **Photos** | Browse another device's photos | Photos (library tab) |
| **Media** | Now playing, playback and volume | Media controls (both meanings) |
| **Ring** | Play a loud sound to find a device | Find my phone, Find this device |
| **Lock** | Lock a computer | — |
| **Notifications** | Mirrored notifications | — |
| **Messages** | SMS and MMS | — |
| **Calls** | Call alerts and controls | Telephony |
| **Touchpad** and **Keyboard** | Use a phone to control a computer | Remote input, Mousepad |
| **Presenter** | Slide remote with pointer | Presentation remote |
| **Drawing tablet** | Pen input from a tablet | Digitizer |
| **Quick actions** | Run preset actions on a PC | Run commands |
| **Keep awake** | Stop a PC from sleeping | Screensaver inhibit |
| **Shared mouse & keyboard** | Move the pointer across screen edges | Share input devices |
| **Second screen** | Use a device as an extra display | Virtual monitor |
| **Phone screen** | View and control the phone on a PC | — |
| **Phone camera** | Use a phone as a webcam or scanner | — |
| **Test connection** | Measure the connection | Ping |
| **Pause connections / Resume** | Stop or restart the service | Disconnect, Keep devices connected, Connect |
| **Ask Pixel 9** | Request access from another device | — |
| **Connection help** | Guided troubleshooting | Connection help (desktop link), Help |

### 7.3 Copy rewrites (examples)

| Today | Proposed |
| --- | --- |
| Hero "Connect your devices. Send files, sync clipboards and control media." | *(removed; empty state in [5.2](#52-desktop-layout))* |
| "Less friction. More flow." / "Good things travel fast." / "From here to there." | *(removed)* |
| "Meet your next connection." | "No devices yet" |
| Dialog "Bring your devices together." | "Add a device" |
| "Finding your other screen." | "Connecting to Pixel 9…" |
| "Make it official." | "Check the code" |
| "This connection ended. The device disconnected or this request is no longer available." | "Pixel 9 stopped responding. Make sure OneConnect is open on it, then **Try again**." |
| "Help goes a long way." | "Help" |
| "Encrypted all the way." | *(moved to Privacy)* |
| Android "Paired devices can send text and files to this phone." | "Once added, Pixel 9 can send you files and text. You choose what else it can do." |
| Android notification "File received / Open OneConnect to save or share it." | "report.pdf from Thomas's ThinkPad" · [Open] [Share] |
| Android service notification "OneConnect is ready / Nearby devices can find this phone" · [Disconnect] | "Connected to Thomas's ThinkPad" (or "Waiting for your devices") · [Send clipboard] [Pause] |
| "Connect an online device to send." | "Pixel 9 is offline. Items you send now go out when it connects." |
| "Blocking stops incoming shares. Things already received stay here, and you can still send." | "Turning this off stops new items. Items you already received stay in Activity." |

---

## 8. Visual design system

Keep the existing identity (charcoal surfaces, mint and lime, Manrope on desktop, the linked-loop mark) and make it systematic, accessible and shared.

### 8.1 Colour roles

Ratios are against the named surface; "card" is `#1C2325` dark or `#FFFFFF` light.

| Role | Dark | Light | Notes |
| --- | --- | --- | --- |
| Page background | `#101416` | `#F5F7F5` | unchanged |
| Card / surface | `#1C2325` | `#FFFFFF` | unchanged |
| Raised / hover | `#232C2E` | `#EDF3EF` | unchanged |
| Text primary | `#F4F7F5` (14.8:1) | `#182420` (14.9:1) | unchanged |
| Text secondary | `#A1ADAB` (6.9:1) | `#64736B` (4.6:1 on page) | unchanged |
| **Text tertiary** | **`#8B9A96` (5.4:1)** — was `#71817D` (3.9:1) | **`#5F6E66` (5.0:1)** — was `#6A7971` (4.25:1) | fixes 1.4.3 |
| Divider (decorative only) | `#2A3335` | `#DCE5DE` | must not be the only boundary of a control |
| **Control border** (inputs, off switches) | **`#63756F` (3.3:1)** | **`#7F9188` (3.3:1)** | new token, fixes 1.4.11 |
| Primary / accent | `#5FE0CD` (9.9:1) | `#087D6D` (5.0:1) | unchanged |
| On primary | `#14221D` (10.2:1 on mint) | `#FFFFFF` | unchanged |
| Secondary (lime) | `#CEF780` (13.1:1) | **`#4E6F12` (5.8:1)** for text — `#659219` (3.7:1) only for graphics or large text | fixes small lime text |
| Danger | `#FFABA2` (8.8:1) | `#B94138` (5.4:1) | unchanged |
| **Warning** | **`#F2C66D` (9.9:1)** | **`#8A5A00` (5.9:1)** | new: Asleep, Send later, partial results |
| Focus ring | 2 px `#5FE0CD` + 2 px offset (11.5:1 on page) | 2 px `#087D6D` + 2 px offset (4.7:1) | always visible, never clipped |

Add `@media (forced-colors: active)` rules: switches and status use system colours (`Highlight`, `CanvasText`) with border and shape cues, and status dots gain icon shapes. Keep the existing `prefers-contrast: more` values.

**Default theme: Match system** on both platforms. Android optionally offers **Use wallpaper colours** (dynamic colour); the brand palette stays the default.

### 8.2 Type

| Desktop (Manrope) | Size / line | Use |
| --- | --- | --- |
| Title L | 22 / 28 px, 650 | Device name in header, dialog titles |
| Title M | 17 / 24 px, 650 | Section headings |
| Body | 14 / 20 px, 450 | Default text, list primary |
| Body S | 13 / 18 px | Secondary lines |
| **Caption (minimum)** | **12 / 16 px** | Meta (time, size). **Nothing smaller.** |

- Remove all 7–11 px styles and uppercase micro-eyebrows.
- Letter-spacing is no tighter than −0.4 px on titles.
- Tabular numbers for sizes, times, progress and battery.

**Android:** use the Material 3 type scale as is (body 14–16 sp, label 12 sp, title 16–22 sp). Remove the 42 sp home title and the forced 11 sp navigation labels. Test at 200% font scale, including Android 14+ non-linear scaling.

### 8.3 Spacing, shape, elevation

- **Spacing:** a 4-point scale (4, 8, 12, 16, 20, 24, 32, 40).
- **Radius:** controls 10 px / 12 dp; cards 14 px / 16 dp; sheets and dialogs 20 px / 28 dp (M3).
- **Elevation:** flat surfaces with borders in dark mode; shadows only for overlays (menus, dialogs, toasts).
- **Hit targets:** desktop minimum 24 × 24 CSS px (WCAG 2.5.8), with 32 px for icon buttons by default; Android 48 dp.

### 8.4 Motion

- **Durations:** 120 ms (feedback), 200 ms (standard), 300 ms (page and sheet).
- **Easing:** standard `cubic-bezier(.2,0,0,1)` and emphasized `cubic-bezier(.05,.7,.1,1)`.
- **Removed:** the decorative hero scene, orbit rings and floating artwork. The only ambient animation is a small "Looking…" indicator in **Nearby** while discovery is actually running.
- **Kept:** list insertion, progress, sheet and dialog entrance, and switch thumbs.
- **Reduced motion:** cross-fades only; progress updates still apply instantly.
- **Desktop gains** an in-app Motion setting (Match system / Reduced / Full).

### 8.5 Icons

Lucide on desktop and Material Symbols on Android, with **the same metaphor for each concept**:

| Concept | Desktop (Lucide) | Android (Material) |
| --- | --- | --- |
| Phone / tablet / laptop / desktop / TV | `smartphone` / `tablet` / `laptop` / `monitor` / `tv` | `smartphone` / `tablet` / `laptop` / `desktop_windows` / `tv` |
| Send files | `file-up` | `upload_file` |
| Send clipboard | `clipboard-paste` | `content_paste_go` |
| Ring | `bell-ring` | `notifications_active` |
| Lock | `lock` | `lock` |
| Media | `circle-play` | `play_circle` |
| Touchpad | `mouse-pointer-2` | `touch_app` |
| Presenter | `presentation` | `slideshow` |
| Browse files | `folder-open` | `folder_open` |
| Photos | `images` | `photo_library` |
| Messages | `message-square` | `sms` |
| Notifications | `bell` | `notifications` |
| Quick actions | `zap` | `bolt` |
| Activity | `history` | `history` |
| Add device | `plus` | `add` |
| Settings | `settings` | `settings` |

Devices report their **type** (phone, tablet, laptop, desktop, TV) in the protocol instead of the UI guessing from the OS.

### 8.6 Components

Both codebases use the same component names so design reviews and tests read the same:

| Component | Purpose and rules |
| --- | --- |
| `DeviceListItem` | Type icon with status badge, name or nickname, status line, battery chip, unread count; quick actions on hover/focus (desktop) or inline (Android card). Accessible name, e.g. "Pixel 9, phone, connected, battery 78%, charging, 2 new items". |
| `DeviceHeader` | Name, status line, connection popover, quick actions |
| `QuickAction` | Icon + label (never icon-only on mobile). When unavailable it stays visible with its reason (tooltip, long-press or helper text), e.g. "Pixel 9 is offline". |
| `ActivityItem` | File, Batch, Text, Link, Clipboard and System variants, with consistent action placement |
| `Composer` | Multiline input, attach, paste, send; drop zone |
| `PermissionRow` | Sentence label, description, control (switch, segmented or chooser); Sensitive tag; OS-permission status with **Fix** |
| `StatusPill` | Connected / Connecting / Paused / Asleep / Offline, with icon shape + text + colour |
| `Banner`, `Toast` / `Snackbar`, `EmptyState`, `Dialog`, `Sheet`, `Tabs`, `SegmentedControl`, `CommandPalette` | Standard behaviour; one implementation each |

### 8.7 Shared tokens and strings

- **`packages/design-tokens/tokens.json`** is the source for colour, type, spacing, radius and motion. A build step generates CSS custom properties for desktop and a Kotlin `Theme` for Android. This was already proposed in `docs/IMPLEMENTATION_PLAN.md` (`packages/design-tokens/`) and is now required.
- **`packages/strings/en.json`** holds all user-facing strings with ICU plural rules. It generates TypeScript and Android `strings.xml`, which keeps names identical across platforms. Translations, including right-to-left languages (Android already sets `supportsRtl`), plug into the same source.
- A **CI check** fails if a UI file contains a hard-coded user-facing string or a raw colour value outside the token files.

---

## 9. Accessibility

**Target: WCAG 2.2 AA** on desktop (Windows and Linux) and Android. Mapping to the findings in [3.5](#35-accessibility-findings):

| Requirement | Plan |
| --- | --- |
| 1.4.3 Contrast, 1.4.11 Non-text contrast | Tokens in [8.1](#81-colour-roles); CI contrast test over the token file |
| 1.4.4 Resize text, 1.4.10 Reflow | Desktop text-size setting and Ctrl +/−/0 zoom (80–200%); single-pane layout below 760 px; no fixed minimum body width. Android at 200% font scale. |
| 2.1 Keyboard | Every action reachable. Roving focus in the device list; arrow keys move, Enter opens. Shortcut list in Help. |
| 2.4.3 Focus order, 2.4.7 Focus visible, 2.4.11 Focus not obscured | No global disable; per-control pending keeps focus. Sticky headers use `scroll-padding`. Focus ring token. |
| 2.5.7 Dragging movements | Every drop target has a button and shortcut equivalent (Send files / `Ctrl+O`) |
| 2.5.8 Target size | 24 × 24 px minimum on desktop (32 px default); 48 dp on Android |
| 3.2.6 Consistent help | Help always last in the sidebar or Settings, same position on both platforms |
| 3.3.7 Redundant entry | Remember addresses and recent recipients; never ask for a name twice |
| 3.3.8 Accessible authentication | Pairing-code comparison has both codes visible together (no memorising). QR and typed-code paths avoid comparison entirely. |
| 4.1.3 Status messages | Polite live region for "report.pdf sent to Pixel 9", "Pixel 9 connected" and incoming items, rate-limited. Progress is announced on focus or at 25% steps. |
| Forced colours / high contrast | `forced-colors` styles; Android high-contrast text tested |
| Motion | System preference by default; in-app override on both platforms |

**Keyboard map (desktop)**

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Command palette: devices, actions, settings, recent items |
| `Ctrl+N` | Add device |
| `Ctrl+O` | Send files to the selected device |
| `Ctrl+Shift+V` | Send clipboard to the selected device; configurable as a **global** shortcut for the default device |
| `Ctrl+1…9` | Switch to device 1–9 |
| `Ctrl+,` | Settings |
| `F1` | Help |
| `Esc` | Close dialog or inspector |

**Testing**

- **Automated:** `@axe-core/playwright` against the built desktop UI using fixture stores; Compose UI tests with `AccessibilityChecks.enable()` and Accessibility Scanner on Android; contrast unit test on tokens.
- **Manual, each release:**
  - Screen readers: NVDA and Narrator on Windows, Orca on GNOME and KDE Plasma, TalkBack on Android.
  - Keyboard-only runs of the six key tasks ([15](#15-how-we-will-measure-success)).
  - 200% zoom and 200% font scale.
  - Windows High Contrast.
  - Reduced motion.

---

## 10. Real-time sync architecture

**Goal:** a change made on one device appears on every connected device about as fast as the network allows, without polling.

### 10.1 Latency targets

Targets are for the local network with both devices connected, measured as p95.

| Change | Target |
| --- | --- |
| Your own UI reflects your own action | Next frame (optimistic); confirmed ≤ 100 ms |
| Device rename / profile change on other devices | **≤ 300 ms** |
| Permission granted or revoked, shown on the other device | ≤ 300 ms. Revocation is enforced locally **before** the network message. |
| Text, link or clipboard delivered | ≤ 150 ms (existing target), plus a delivery receipt |
| Transfer progress | ≥ 5 UI updates per second while active; completion shown ≤ 200 ms |
| Battery, media and now-playing changes | ≤ 300 ms after the OS reports them; playback position extrapolated locally |
| Device leaves cleanly (quit, pause, sleep, network handover with warning) | ≤ 1 s |
| Device disappears silently | ≤ 20 s on desktop; ≤ 45 s for an idle Android phone (platform limits, [10.6](#106-discovery-presence-and-reconnection)) |
| Reconnect after a network change or restart | ≤ 3 s after the network is usable |

### 10.2 Overview

```
 Remote device ──TLS──► Engine (Rust) ──┬─► Daemon IPC subscription ──► Tauri host ──Channel──► React store ──► UI
   ▲                       │ revisioned  │      (desktop)                  └─► tray, notifications, shortcuts
   │ Profile/Grants/Bye    │ change log  └─► JNI event pump (Android) ──► Kotlin StateFlow ──► Compose UI,
   └───────────────────────┘                                              notifications, tiles, share targets
```

### 10.3 Engine: one revisioned state store and an event stream

- **Every mutation of engine state goes through one function.** It increments a monotonic `revision: u64` and emits typed events on a bounded `tokio::sync::broadcast` channel (about 1,024 entries).
- **`Engine::subscribe()` atomically returns** `(revision, Snapshot, Receiver<EventBatch>)` under the state lock, so no change can fall between the snapshot and the first event.
- **Event types are small and typed:**

```rust
pub struct EventBatch { pub revision: u64, pub events: Vec<EngineEvent> }
pub enum EngineEvent {
    LocalDevice(LocalDevice),
    Peer(Peer),                        // upsert: profile, presence, battery, grants, capabilities
    PeerRemoved { id: String },
    PairingRequest(PairingRequest),    // upsert
    PairingRequestRemoved { id: String },
    Transfer(Transfer),                // upsert; progress coalesced to ≤ 10 Hz per transfer
    Message(Message),
    Delivery { id: String, state: DeliveryState },
    Library { peer_id: String },       // remote shared folders changed: refresh open views
    Media(RemoteMedia),
    Resync,                            // consumer fell behind: fetch a new snapshot
}
```

- **Coalescing:** latest-wins for high-frequency keys (progress, media position). Terminal events (complete, failed, removed) are never dropped.
- **Lagging consumers get a `Resync`** and fetch a fresh snapshot. Clients ignore events at or below their revision and resync on a gap, so they always converge.
- **New runtime fields on `Peer`:**
  - `deviceType`; `presence` (`connected | connecting | paused | asleep | offline`).
  - `via` (`lan | tailscale | relay | bluetooth`); `rttMs`; `offlineReason`.
  - `grantsToPeer` and `grantsFromPeer`; `capabilities`.
  - `lastSeen`, which is now **persisted** for offline display.

### 10.4 Protocol v5

ALPN becomes `oneconnect/5`. Both devices must update together, as the alpha already requires. Existing strict parsing (`deny_unknown_fields`, size bounds) stays.

| Message | Purpose | Rules |
| --- | --- | --- |
| `profile { name, deviceType, revision }` | **Fixes the rename delay.** Sent right after authorisation and immediately on every local change. | The receiver validates it (same label rules), updates the peer, **persists it to the trust record** (debounced atomic write) and emits `Peer`. Rate-limited. Before approval it may update the name shown in the pairing request. |
| `capabilities { features: {id: version} }` | What this build and platform can do (e.g. `media.control: 1`, `files.browse: 1`) | Sent once after authorisation. The UI shows only actions both sides support. Future messages are gated by negotiated features. |
| `grants { allowed: [id], revision }` | What this device currently allows the peer to do | Sent after authorisation and on every change. Drives the **You can** section and hides dead-end buttons. Enforcement still happens on the granting side. |
| `grantRequest { feature }` | **Ask Pixel 9** | Shows as a notification on the owner's device: Allow / Not now. Rate-limited per feature. |
| `bye { reason }` | Graceful disconnect: `quit`, `paused`, `sleep`, `network`, `duplicate` | The peer shows **Paused** or **Asleep** instantly instead of waiting for a timeout |
| `delivered { id }` / `opened { id }` | Receipts for text, links and clipboard | Powers "Delivered" and "Opened" in Activity |
| `ping { nonce }` / `pong { nonce }` | Replaces the empty keepalive and measures round-trip time | Used by **Test connection** and the status line |

**Security notes**

- Names from mDNS TXT records are unauthenticated. They may label **Nearby** devices only. For paired devices, names change only through an authenticated `profile` message, which blocks LAN spoofing of a known device's name.
- Grants are owned by the granting device. A `grants` message from a peer never changes local permissions.

### 10.5 Persistence

- **Peer profile** (name, type) and `lastSeen` are written to the trust store on change, debounced by 500 ms and written atomically. Runtime readings (battery, online, media) are still never persisted, as today.
- The local profile has one source of truth in the engine. On Android, remove the duplicate `device_name` preference in favour of the engine's `name.txt`, or keep the preference as a write-through cache only.
- **Name rules unified:** 1–64 characters (grapheme clusters), no control characters, trimmed. The same validation runs in the engine, the desktop UI and the Android UI; today it is 64 characters in both UIs and 80 bytes in the engine.

### 10.6 Discovery, presence and reconnection

| Area | Today | Change |
| --- | --- | --- |
| **Listening port** | Random on every desktop start; Android uses 45454 | **Stable default port**, the same on every platform. Fallback to the next free port in a small range; the chosen port is saved and reused. The installer adds the firewall rule. |
| **mDNS updates** | Name changes ignored; addresses updated only when offline | Update **Nearby** names from TXT records. A trusted device's announcement triggers an **immediate** dial when it is offline. Handle `ServiceRemoved` so Nearby devices disappear. Re-announce on rename and network change. |
| **Fallback discovery** | mDNS only | Add a UDP broadcast beacon and unicast probes to last-known addresses. UDP broadcast is KDE Connect's long-standing method, and its Android app turned mDNS off by default in 1.34. |
| **Who dials** | Only the lower identity dials, every 5 s | **Both sides may dial.** Duplicate sessions keep the one initiated by the lower identity; the other closes with `bye{duplicate}`. Exponential backoff 0.5 s → 30 s with jitter, reset on network change or announcement. |
| **Addresses** | One address per peer | Keep several known addresses per peer (LAN, Tailscale, last three seen) and **race them** with a 250 ms stagger, reusing the QR code's endpoint racing |
| **Liveness** | Ping every 25 s, 75 s read timeout | PC↔PC: ping every 5 s, offline after 3 misses (15 s). Links to a phone: every 10 s while its app is open, 15 s otherwise (offline after 3 misses, 45 s). An idle phone's network is suspended, so faster pings would only cause reconnect churn and battery drain. OS TCP keepalive as a cheap backstop. |
| **Graceful exits** | None | `bye` on quit, pause, sleep and network loss. Desktop listens for suspend (Windows power-broadcast, Linux logind `PrepareForSleep`). |
| **Network changes** | Not observed | Desktop: Windows `NotifyIpInterfaceChange`, Linux netlink or NetworkManager signals. Android: `ConnectivityManager` default-network callback. On change: re-announce, refresh addresses, dial trusted peers immediately. |
| **Android idle** | Foreground service only | Offer **Keep connected while idle** with battery-optimisation exemption guidance, as KDE Connect does. Evaluate CompanionDeviceManager association for background allowances (availability to verify). Doze still bounds silent-drop detection, hence the 45 s target. |
| **Android 17** | Implicit local-network access (target SDK 36) | Before raising the target SDK to 37: declare and request `ACCESS_LOCAL_NETWORK` in onboarding; handle denial and revocation (blocked TCP connections typically time out). Test whether Tailscale `100.64.0.0/10` traffic is treated as local; Google's documentation does not say. |

### 10.7 Desktop: push from engine to screen

1. **Daemon `subscribe` request** keeps the named pipe or Unix socket open. The first frame is `{type: "snapshot", revision, snapshot}`, then `{type: "events", revision, events}`. Each client has a bounded queue; overflow sends `{type: "resync"}`. Same-user verification is unchanged.
2. **Persistent client in the Tauri host.** One long-lived subscription and one runtime replace a new runtime and pipe per request (`crates/daemon/src/lib.rs:57`). Requests use a persistent connection with IDs.
3. **Tauri host forwards to the webview** through an ordered `tauri::ipc::Channel`. The same subscription feeds the tray menu, notifications and global shortcuts, so they work with no window open.
4. **Webview store:** an external store read with `useSyncExternalStore`, keyed by revision.
   - Remove the 2 s interval and the global `busy`/`acting` lock.
   - Each action returns the revision that reflects it. The control stays pending until the store reaches that revision.
   - Errors attach to the control or flow that caused them.
5. **Safety net:** on window focus, and every 60 s, compare a cheap `revision` request and fetch a snapshot only if it differs.
6. **No window, no webview.** Start-at-sign-in launches the host in tray mode with no window. The webview is created on demand and destroyed on close, releasing its memory; the existing "low memory target" hint becomes a secondary measure.

### 10.8 Android: push from engine to screen

1. **JNI event pump:** add `awaitEvents(sinceRevision, timeoutMs): String`. It blocks until events exist or the timeout expires, and returns a batch or `resync`. A single coroutine owned by `ConnectionService` calls it in a loop, which avoids JNI up-calls and thread-attach lifetime problems. Events update `ConnectionRepository`'s `StateFlow`.
2. **Remove** the 0.5–2 s service poll (`ConnectionService.kt:110`). Notifications, the media session, tiles and Direct Share shortcuts react to events, so a renamed PC also updates its share-sheet target immediately.
3. **Clipboard:** replace the 1 s loop in `MainActivity.kt:84-98` with `ClipboardManager.addPrimaryClipChangedListener` while the app has focus, plus one check in `onWindowFocusChanged(true)`. Android only delivers clipboard access to the focused app or the default keyboard.
4. **Addresses in Settings:** refresh on network-change events instead of every 5 s.

### 10.9 Event-driven providers on desktop

| Provider | Today | Change |
| --- | --- | --- |
| Clipboard | Wakes every 750 ms, clones the engine snapshot, applies incoming clips late (`crates/daemon/src/clipboard.rs:17`) | Apply incoming clips on the engine event. Watch the OS clipboard with Windows `AddClipboardFormatListener` (message-only window). X11 XFixes selection events. Wayland `ext-data-control-v1` or `wlr-data-control` where the compositor offers it (wlroots, KWin), focus-based otherwise; verify each compositor and document GNOME's behaviour. Respect sensitivity hints: Windows `ExcludeClipboardContentFromMonitorProcessing`, KDE `x-kde-passwordManagerHint`, Android `ClipDescription.EXTRA_IS_SENSITIVE`. |
| Media | Wakes every 500 ms to check queued commands; reads the player every 1 s, which on Linux launches six `playerctl` processes (`crates/daemon/src/media.rs:6`) | Run commands as soon as they arrive. Windows: system media transport session events (sessions, properties, playback, timeline). Linux: MPRIS over D-Bus (`zbus`) `PropertiesChanged` and `Seeked` signals. Send position + timestamp + rate; receivers extrapolate. Artwork thumbnails (≤ 256 px) only when they change. |
| Battery | Poll every 30 s (`crates/daemon/src/battery.rs:9`) | Windows `PowerSettingRegisterNotification` (battery percentage, AC/DC source). Linux UPower `DisplayDevice` property signals. Keep a 5-minute safety refresh. |
| Network | — | As in [10.6](#106-discovery-presence-and-reconnection) |

### 10.10 Optimistic UI and ownership rules

- **Local preferences** (theme, motion, density) apply immediately and persist in the background.
- **Engine-owned changes** (rename, grants) render optimistically with a `pending` flag. They confirm when the store reaches the action's revision. On failure they revert with an inline message.
- **Revocations** are enforced in the engine first, then announced. Security never waits for the network.
- **Single writer per value, so no merge conflicts:**
  - Profile: owned by that device.
  - Grants: owned by the granting device.
  - Nicknames: local only.
  - Shared clipboard: last writer wins, with origin ID and content hash to prevent loops.

### 10.11 Tests that keep it instant

| Test | Assertion |
| --- | --- |
| Engine, two loopback peers | Rename → peer snapshot shows the new name ≤ 300 ms; trust file contains it; peer restart keeps it |
| Grants | Toggle → peer receives `grants` ≤ 300 ms; revoked operation rejected before the ack |
| Presence | `bye` → peer offline ≤ 1 s with reason; killed process → offline within 3 missed pings |
| Reconnect | Restart either side → session restored ≤ 3 s via stable port, with no mDNS |
| Daemon subscribe | Ordered revisions; resync on overflow; resubscribe after daemon restart |
| Desktop store | Stale revisions ignored; per-control pending; no global lock; focus kept |
| Android | JVM reducer tests; emulator test: desktop rename visible in the Android UI ≤ 1 s (CI budget) |
| Spoofing | mDNS TXT can't rename a paired device |
| Benchmarks | Re-run `scripts/benchmark-daemon.ps1` and the idle samples: idle CPU and wakeups should fall once polling is gone; record before and after |

### 10.12 Expected efficiency gains

Removing polling eliminates, in steady state:

- On desktop, a new runtime, pipe connection and full snapshot serialisation every 2 s.
- On desktop, full engine snapshot clones every 750 ms (clipboard loop) and every 500 ms (media loop), even when neither feature is in use.
- On Android, a full JNI snapshot encode/decode every 0.5–2 s.
- On Linux, six `playerctl` process launches per second while media sharing is on.

This supports the existing idle budgets (desktop under 0.5% CPU; Android ≤ 2 points of battery over 8 hours) rather than costing extra. Measure before claiming it.

---

## 11. Features: KDE Connect parity and beyond

### 11.1 What KDE Connect offers now

- **Plugin trees:** 31 desktop and 24 Android plugins, the same set the repository audited. No new plugins since.
- **Recent Android releases:**
  - 1.34.0 (Nov 2025) turned mDNS discovery **off** by default.
  - 1.35 added the **Digitizer** (drawing tablet), split TV input from remote input and let volume keys change slides.
  - 1.35.16 made remote keyboard work without the custom keyboard, added sharing several URLs and a Run Command "Clear output".
  - 1.36.0 (Oct 2026) and 1.37.0 (25 Oct 2026, internal changes only).
- **August 2026 Android redesign (testing):**
  - Home cards with plugin shortcuts, battery and connection type.
  - A pairing overlay instead of notifications.
  - Controls grouped near the bottom.
  - Permission prompts only when a feature needs them.
  - A clear split between global and per-device settings.
  - A merged music screen.
  - A Required Permissions screen for Android 17.
- **Desktop:** Gear 26.04 adds OS-specific sample commands. Virtual display works Linux→Linux over RDP; an Android receiver is an open merge request.
- **Platform notes** (KDE userbase): clipboard on Android 10+ needs **Send clipboard**, a Quick Settings tile or root workarounds; Android 15+ hides sensitive notification content; Bluetooth connections are enabled by default in recent versions.

KDE's own redesign confirms the direction here: shortcut cards, contextual permissions and a clear global/per-device split. OneConnect can be better in six places:

- Instant state.
- A unified Activity thread.
- Two-way-visible grants with requests.
- Windows coverage of features KDE limits to Linux (battery on Windows, input sharing, drawing tablet).
- Reliable, resumable transfers.
- A real photo browser.

### 11.2 Parity map: every KDE plugin

**Tiers** are defined in [12](#12-permissions-and-privacy-model). **Phases** are defined in [14](#14-roadmap).

| KDE plugins (desktop / Android) | OneConnect feature | How it's better | Directions | Tier | Phase |
| --- | --- | --- | --- | --- | --- |
| share / share | **Send files**, **Send text** | Composer, drag and drop, folders, pause/resume, send later, several recipients, receipts, link detection, Direct Share, Downloads saving | All ↔ all | Basic | Partial → P2 |
| clipboard / clipboard | **Send clipboard**, **Shared clipboard**, **Clipboard history** | Event-driven; images and rich text; sensitive-content skip; one-click tile, tray and shortcut | All ↔ all | Personal | Partial → P2/P3 |
| battery / battery | **Battery** | Both directions, including Windows (KDE's Windows build omits it); low and full alerts; last-known value with age | All ↔ all | Basic | Done → P2 polish |
| connectivity-report / connectivityreport | **Signal** (in phone status) | Signal bars and network type in the device header and tray; stale-state handling | Phone → PC | Personal | P3 |
| findmyphone, findthisdevice / findmyphone, findremotedevice | **Ring** | Both directions; alarm volume through silent mode (Android); stop from either side, notification or volume key; optional torch flash; auto-stop at 30 s | All ↔ all | Basic | P3 |
| lockdevice / — | **Lock** | Lock state shown; auto-lock when the phone leaves (Proximity lock, B9) | Phone → PC | Personal | P3 |
| ping / ping | **Test connection** | Shows round-trip time and path, not just a "Ping!" notification | All ↔ all | Basic | P2 |
| mpriscontrol, mprisremote / mpris, mprisreceiver | **Media** | Both directions (adds PC → phone control); artwork; smooth extrapolated position; player picker; browser players; event-driven | All ↔ all | Personal | Partial → P3 |
| systemvolume, remotesystemvolume / systemvolume | **Media › Volume** | Per-output device, mute, inside the media screen rather than a separate tab | All ↔ all | Personal | P3 |
| pausemusic / — | **Pause media during calls** | Automation preset; resume after the call; pause or mute choice | Phone → PCs | Personal | P3 |
| notifications, sendnotifications / notifications, receivenotifications | **Notifications** | Per-app filters with suggestions; inline reply and actions; dismiss sync; privacy mode (hide content until hover or focus); history; respects Android 15+ redaction | Both ways | Sensitive | P3 |
| sms / sms | **Messages** | Conversations with search; images (MMS); quick reply from desktop notifications; contact names and photos | Phone ↔ PC | Sensitive | P4 (Play policy) |
| telephony, mmtelephony / telephony | **Calls** | Caller name and photo; mute ringer; missed-call alerts; Linux modem support (ModemManager) | Phone → PC; Linux modem | Sensitive | P4 |
| contacts / contacts | **Contacts** (supports Messages and Calls) | No separate page; names everywhere they help; optional vCard export | Phone → PC | Sensitive | P4 |
| mousepad, remotecontrol, remotekeyboard / mousepad, mousereceiver, inputdevicesreceiver, remotekeyboard, remotekeyboardime | **Touchpad**, **Keyboard**, **Remote control** (TV layout) | Gestures (two-finger scroll, pinch, three-finger swipe), sensitivity, modifier keys, phone voice typing into the PC; PC keyboard types on the phone without a custom keyboard | Phone → PC; PC → phone | Sensitive | P3 (phone→PC), P4 (PC→phone) |
| presenter / presenter | **Presenter** | Next/back with volume keys, gyro pointer, black screen, elapsed-time vibration | Phone → PC | Sensitive | P3 |
| digitizer / digitizer | **Drawing tablet** | Windows support (synthetic pen input) as well as Linux (uinput) | Tablet → PC | Sensitive | P4 |
| runcommand, remotecommands / runcommand | **Quick actions** | Safe presets (Lock, Sleep, Shut down, Mute, Open app or URL) plus custom commands with confirmation and output; Android device controls and tiles; never arbitrary peer shell text | Phone → PC | Sensitive | P3 |
| screensaver-inhibit / — | **Keep awake** | Quick toggle and automations (while presenting, while media plays, while connected) | Phone → PC | Personal | P3 |
| sftp / sftp | **Browse files** + **Shared folders** | Scoped to chosen folders; thumbnails; previews; uploads only when allowed; no full-storage exposure | All ↔ all | Personal | P3 |
| shareinputdevices, shareinputdevicesremote / inputdevicesreceiver | **Shared mouse & keyboard** | Windows and Linux (KDE is Linux-only); Android tablet as receiver | PC ↔ PC, PC → tablet | Sensitive | P4 |
| virtualmonitor / — | **Second screen** | Android tablet receiver (KDE's is unmerged); low-latency hardware codec | PC → tablet or PC | Sensitive | P5 |
| *Bluetooth backend* | **Bluetooth connection** | Automatic fallback transport; same identity and grants | All | — | P4 |
| *Plasma Browser Integration* | **Browser extension** | Send tab, open on device, control web media; Chrome and Firefox | Browser ↔ devices | Basic | P5 |
| *Android Quick Settings tile, device controls* | **Quick Settings tiles**, **widgets** | Send clipboard, Touchpad, Ring, Lock PC, Pause | Phone → PC | — | P2 |
| *KDE Connect SMS app, kdeconnect-cli* | **Messages** tab, **`oneconnect` CLI** | Integrated in the device page; CLI for scripts | — | — | P4/P5 |
| *KDE protocol* | **KDE compatibility adapter** | Dropped by owner, 29 Oct 2026: no interoperability with KDE Connect devices | — | — | — |

### 11.3 Beyond KDE Connect

| ID | Feature | What it does | Why it matters | Feasibility notes | Phase |
| --- | --- | --- | --- | --- | --- |
| B1 | **Activity thread** | Everything exchanged with a device in one timeline with a composer | Replaces three pages; find anything by device | UI + persisted history | P2 |
| B2 | **Drag and drop, Send to, Direct Share** | Send from where files already are | Fewest steps | Tauri drop events; file-manager actions; Android sharing shortcuts | P2 |
| B3 | **Send later** | Queue for offline devices; auto-send on connect | No dead ends | Engine queue with expiry | P2 |
| B4 | **Ask before receiving** | Per-transfer approval for devices that aren't yours | Safe sharing with friends | Existing offer/accept handshake | P2 |
| B5 | **Grant requests (Ask Pixel 9)** | Request a permission from the other device | No hunting for the right switch on the other device | Protocol v5 | P2 |
| B6 | **Trust profiles** | "My device" vs "Someone else's" presets at pairing | Good defaults, one decision | UI + grants | P2 |
| B7 | **Photos** | Stream the phone's gallery thumbnails; albums; drag out; **Recent photos** strip | A core Phone Link feature, done locally | MediaStore paging; thumbnail cache | P3 |
| B8 | **Instant screenshots** | New phone screenshots or photos appear on the PC (opt-in, per device) | Continuity-style workflow | MediaStore observer (foreground service) | P3 |
| B9 | **Proximity lock** | Lock the PC when your phone disconnects or moves away | Security convenience | Presence + optional Bluetooth signal; Windows `LockWorkStation`, Linux `loginctl lock-session`. Unlocking a PC is out of scope. | P3 |
| B10 | **Phone status** | Storage free, signal, Wi‑Fi, ringer mode; set Silent or Vibrate from the PC | Glanceable control | Ringer change needs Do Not Disturb access on Android | P3 |
| B11 | **Focus sync** | Mirror Do Not Disturb between phone and PC | Fewer interruptions | Android notification-policy access; Windows support limited (no public focus API); verify | P4 |
| B12 | **Clipboard images and history** | Copy an image on the phone, paste it on the PC | KDE is text-only | Size limits; sensitive-content skip | P3 |
| B13 | **Open on device** | Send a link that opens on the other device (per-device opt-in); send the current browser tab | Handoff for everyone, not only devices on the same Google account (Android 17 Continue On) | Share target + browser extension | P3/P5 |
| B14 | **Phone camera** | Use the phone as a webcam; **take a photo or scan a document into the PC** | Continuity Camera / Phone Link camera equivalents | Windows virtual camera API (Windows 11); Linux PipeWire source or v4l2loopback; Android CameraX | P5 |
| B15 | **Phone screen** | View and optionally control the phone on the PC | Phone Link's mirroring without vendor lock-in | MediaProjection consent per session; control via an accessibility service (Play review) or an advanced wireless-ADB mode | P5 |
| B16 | **Automations** | "When … then …" presets: phone rings → pause media; phone leaves → lock PC; phone connects → start shared clipboard; low battery → alert | Join- and Tasker-style power without scripting | Local rules engine; only granted actions | P4 |
| B17 | **Guest sharing** | "Receive from anyone nearby for 10 minutes" with per-item approval, no pairing | LocalSend and Quick Share style for one-off sharing | Separate restricted session type; no other grants | P4 |
| B18 | **Share by link** | Send to or receive from a device without OneConnect (iPhone, a friend's laptop) via a local web page, QR and PIN | Covers Apple devices without native apps | Local HTTPS with a one-time PIN; LAN only; time-limited | P5 |
| B19 | **Remote connections** | Reach your devices away from home (direct or relay; Tailscale aware) | Already in the implementation plan; surfaced simply | Iroh or own relay; self-hostable | P5 |
| B20 | **Device groups** | "Send to all my devices", "My computers"; per-feature routing (e.g. media notifications from the most recent PC) | Multi-device homes | Engine routing | P4 |
| B21 | **Privacy overview and access history** | Who can do what with this device; recent access to sensitive features | Trust and transparency | Local, encrypted log; retention setting | P2/P3 |
| B22 | **Connection help** | Guided diagnostics with fixes | KDE documents troubleshooting on its wiki; this runs the checks for you | [6.8](#68-errors-offline-and-troubleshooting) | P2 |
| B23 | **Command palette and global shortcuts** | Search and run anything; send clipboard from anywhere | Speed for keyboard users | Tauri global-shortcut plugin | P2 |
| B24 | **Widgets** | Android home-screen device widget (battery + quick actions); desktop tray device menu | Glanceable status | Glance; Tauri tray | P2/P3 |
| B25 | **Nicknames and device types** | Your label for others' devices; proper icons | Clarity in multi-person homes | Protocol `profile` + local nickname | P1/P2 |
| B26 | **Photo backup and folder sync** | Selective one-way backup, then two-way sync with conflict copies | Already in the plan; needs durable manifests | After resumable transfers | P5 |
| B27 | **Wi‑Fi and hotspot helper** | Share the PC's current Wi‑Fi to the phone; open the phone's hotspot settings from the PC | Instant-hotspot-like help | Android does not let third-party apps toggle tethering; research only | Research |
| B28 | **Delivery and open receipts** | Know a message arrived or was opened | Confidence without checking the other device | Protocol v5 | P2 |

---

## 12. Permissions and privacy model

### 12.1 Tiers and defaults

| Tier | Features | "My device" default | "Someone else's" default |
| --- | --- | --- | --- |
| **Always** (part of pairing) | See name, type and connection status; **Test connection** | On | On |
| **Basic** | Send you files (automatic or ask), send you text and links, ring this device, see your battery | On; files accepted automatically | Files and text on, **Ask each time**; ring and battery off |
| **Personal** | Use your clipboard, control your media and volume, browse your shared folders (needs folders chosen), see your photos (needs OS permission), phone status, keep awake, lock this PC | Clipboard and media on; folders and photos off until chosen | Off |
| **Sensitive** | See notifications, messages, calls, contacts, control mouse and keyboard, run quick actions, phone screen, phone camera, second screen, shared mouse & keyboard, drawing tablet | Off; enable individually, with OS permission steps | Off; extra warning when enabled |

### 12.2 Rules

- **The granting device owns each grant.** It is per device and per direction, sent to the peer through `grants` and enforced only by the granting engine.
- **Revocation is immediate and local first.** Active sessions of that feature stop: input control ends, browsing closes, a running transfer is cancelled as today.
- **Sensitive features show an active-session indicator** while in use ("Pixel 9 is controlling this PC · **Stop**") and always offer a one-click stop.
- **Pause all sharing** (Settings › Privacy, tray, Quick Settings) suspends every grant except Always, without forgetting devices.
- **Access history** records use of Personal and Sensitive features (who, what, when; no content). It is local only, with the same retention setting as Activity.
- **Forgetting a device clears its grants.** Adding it again starts from the profile defaults: the current "new pairing resets consent" rule.
- **Quick actions** run only locally configured command IDs, never peer-supplied shell text, as `docs/IMPLEMENTATION_PLAN.md` already requires.
- **Android policy-restricted permissions** (SMS, call log, accessibility for input control) follow Google Play's documented exceptions. APK and store builds may differ, and the UI says so plainly.

---

## 13. Platform integration

### 13.1 Desktop (Windows and Linux)

| Integration | Plan |
| --- | --- |
| **Tray icon and menu** | Per device: status and battery, then Send files…, Send clipboard, Ring. Then Open OneConnect, Pause connections, Quit. Tauri tray with a native menu (Linux needs StatusNotifierItem; on GNOME without the AppIndicator extension, fall back to a "Running in the background" notification and the launcher). |
| **Notifications** | Owned by the Tauri host in tray mode (it holds the event subscription). Actions: Open, Show in folder, Copy, Review, Accept/Decline. Clicking opens the exact item through a deep link. Windows toasts need an app user model ID on the Start-menu shortcut, which NSIS must create. |
| **Start at sign-in** | Default on after first run; launches the host in tray mode without a webview |
| **Single instance and deep links** | A second launch focuses the existing window and forwards arguments (`--send <files>`); `oneconnect://` URLs |
| **Drag and drop** | Onto device rows, the device page and the composer |
| **Send to from file managers** | Windows: a "Send to" shortcut first; a Windows 11 modern context-menu entry later (needs packaged identity). Linux: Dolphin service menu, Nautilus extension, Nemo and Thunar actions. All call `oneconnect send --pick <files>`, which shows a device picker. |
| **Global shortcuts** | Send clipboard to the default device; open the command palette |
| **CLI** | `oneconnect devices`, `send --to "Pixel 9" <files>`, `clipboard send`, `ring` — extends `crates/cli` |
| **Window** | Remembers size and position; closing hides the window and destroys the webview; Quit is in the tray and app menu |

### 13.2 Android

| Integration | Plan |
| --- | --- |
| **Direct Share** | One sharing shortcut per added device, updated instantly on rename or presence change |
| **Quick Settings tiles** | Send clipboard (opens a transparent activity to satisfy Android's clipboard-focus rule, as KDE does), Touchpad, Ring PC, Pause OneConnect |
| **App shortcuts** (long-press icon) | Send clipboard, Add device, Touchpad |
| **Notifications** | Channels: Connection status (low), Received items, Pairing requests (high), Ring (alarm), Media. Actions as in [6.5](#65-receive-and-act). The service notification shows connected devices with **Send clipboard** and **Pause**. |
| **Widgets** | Device widget with status, battery and two quick actions (Glance) |
| **Media** | The PC's player appears in system media controls (exists), under the renamed option **Show in media controls** |
| **Adaptive layouts** | Navigation suite plus list-detail on tablets and foldables; predictive back (on by default for apps targeting Android 16) |
| **Files** | Received files saved to Downloads/OneConnect via MediaStore; Photo Picker for selections; SAF trees for shared folders |
| **Permissions** | Asked in context, with a rationale and recovery: local network (Android 17), notifications, camera (scanner), photos, notification access, SMS and phone (Play exception), accessibility (input), screen capture (per session), battery-optimisation exemption (optional) |
| **OEM specifics** | Xiaomi HyperIsland options appear only on HyperOS; other OEM battery guidance appears in Connection help |
| **Per-app language** | Locale configuration for Android 13+ |

---

## 14. Roadmap

Sizes are relative (S, M, L, XL), not calendar promises. Each phase ends with its acceptance gate, and the [feature ledger](docs/FEATURES.md) is updated only from verified results.

### Phase 0 — Fix what hurts now (S–M)

Can ship before the redesign; touches existing screens only.

1. **Rename propagation hotfix:**
   - Protocol v5 `profile` message.
   - Persist peer names to the trust store.
   - Update Nearby names from mDNS; handle `ServiceRemoved`.
   - Unified 1–64-character name rule.
2. **Stable default port** with saved fallback; firewall rule in the Windows installer.
3. **Remove the global busy lock** (per-control pending) and scope errors to their source.
4. **Copy and names** from the glossary on existing screens. Remove slogans, the profile chip and the breadcrumb. Fix the dropdown chevron.
5. **Accessibility tokens:** tertiary text, control borders, lime text, 12 px minimum, `forced-colors` styles.
6. **Theme default Match system** on both apps.
7. **Better default names:** pretty hostname on desktop, `Settings.Global.DEVICE_NAME` on Android.
8. **Smaller fixes:**
   - Android: ask for notifications after the first pairing.
   - Android: show the Xiaomi option only on HyperOS.
   - Rename the service action **Disconnect** to **Pause**.
   - Make addresses copyable.

**Gate:**

- A rename shows on the peer within the next UI poll (≤ 2 s) and survives a restart.
- No dropped clicks.
- Token contrast test passes.
- Existing Rust, desktop and Android test suites pass.

### Phase 1 — Real-time foundation (L)

1. Engine revision and event stream; `Engine::subscribe`.
2. Daemon `subscribe` streaming; persistent host client.
3. Tauri Channel and React external store; remove polling.
4. JNI `awaitEvents`, Kotlin event reducer; remove the service poll and clipboard loop.
5. Protocol v5 complete: `capabilities`, `grants`, `bye`, `delivered`, `ping` with nonce.
6. Presence, liveness, network-change triggers, two-sided dialing, address racing, UDP beacon fallback.
7. Event-driven clipboard, media and battery providers.

**Gate:** every row of [10.1](#101-latency-targets) met in automated tests on CI runners; idle CPU and wakeups recorded before and after (no regression); Android emulator propagation test passes.

### Phase 2 — New structure and core flows (XL)

1. Design tokens and shared strings packages; component library on both platforms.
2. **Desktop:**
   - Two-pane responsive shell; device page; Activity and composer; drag and drop.
   - Add device dialog; post-pairing setup; device settings; app settings.
   - Command palette.
   - Tray, notifications, autostart, single instance, deep links; file-manager Send to.
3. **Android:**
   - Stable navigation; device screen with quick-action grid; Activity and composer.
   - Add device sheet with Scan code / Show my code; post-pairing setup.
   - Downloads saving; Direct Share; Quick Settings tiles; app shortcuts; notification actions.
   - Adaptive layouts; Android 17 permission flow.
4. **Features:** send later, ask before receiving, grant requests, trust profiles, test connection, Activity persistence with retention, connection help, privacy overview.

**Gate:**

- Step counts in [3.2](#32-unnecessary-steps) met.
- Automated WCAG 2.2 AA checks pass.
- **Waived by owner, 28 Oct 2026:** the participant usability round, SUS ≥ 80 target, observed participant timings/step counts, and manual accessibility passes (screen readers, keyboard, scaling/large text, high contrast and reduced motion). No participants are available. These are waived acceptance requirements, not completed tests or accessibility certification; they do not block Phase 2 progression.

#### Phase 2 progress

Status on 28 Oct 2026. "Done" means implemented with automated tests on this branch. Emulator and Linux evidence is recorded in the Gate row; the Windows follow-up below verifies the desktop command boundary and connection lifecycle. Every implementation item is done. Manual accessibility and participant usability requirements are waived by the owner's 28 October decision; other outstanding physical-device/platform checks remain open.

| Item | Status |
| --- | --- |
| Shared tokens and strings | Done. `packages/design-tokens/tokens.json` and `packages/strings/en.json` (ICU plurals) generate desktop CSS and TypeScript, Android `Tokens.kt` and `strings.xml`, and the desktop host's Rust strings (`scripts/generate-shared.mjs`). CI fails on stale output, raw colours, hard-coded text in desktop TSX, and hard-coded text in every Android Kotlin file: composables use `stringResource`; code outside composition returns `UiText`, resolved where it is shown. A literal that is not interface text (a file name, a debug tag) is marked `// not interface text`. |
| Desktop shell | Done: two-pane layout (280 / 240 px sidebar, single pane below 760 px); device list with status, battery, unread count, hover/focus quick actions and arrow-key focus; Nearby with Add; device page (quick actions, tabs only for allowed features, Ask rows, offline help, Activity thread, composer with Enter to send and link detection); drag and drop onto the window; device settings in both directions with nickname; Choose what to share after pairing; app settings in §6.9 order with motion, text size and density; privacy overview; command palette; connection help with real checks; keyboard map; polite live announcements. |
| Desktop host | Done: tray menu per device (Send files…, Send clipboard, Open), Open and Quit; native notifications for files, text, links, pairing requests and file offers that open the right screen when clicked, with Accept/Decline on file offers and Open link on links (Windows toast `Activated` in process, Linux D-Bus `ActionInvoked` through notify-rust; a click after OneConnect quit only launches it); start at sign-in in tray mode (on after first run in release builds); single instance with `oneconnect://` deep links; window size/position remembered; closing the window destroys the webview and keeps OneConnect in the tray; without a tray host (GNOME without AppIndicator) a one-time "still running" notification, the launcher, and Quit in Settings; file-manager Send to (`oneconnect-desktop --send <files>` from a Windows SendTo shortcut, Dolphin service menu, Nautilus extension (needs nautilus-python), Nemo action and Thunar Send To entry, then a device picker; paths stay native); opt-in global shortcut Ctrl+Alt+V for Send clipboard. |
| Android structure | Done: stable Devices / Activity / Settings, device screen pushed on phones, navigation rail at ≥ 600 dp and list-detail at ≥ 840 dp; device cards with Send files and Send clipboard; quick-action grid; one Activity thread and composer; device settings in both directions with Ask; Add device sheet (Scan code, Nearby, Other ways); Choose what to share after pairing; Show my code (single-use QR shown by the phone); after a QR scan, one question on the device that showed the code ("Add Pixel 9 (Android phone)? Not now / Add") instead of a code comparison, on both platforms (the scanner consents once its secret is acknowledged over the identity pinned in the code); unread counts; privacy overview and connection checks (service, network, discovery, local network access, battery optimisation) in Settings. `NavigationSuiteScaffold` picks the bar or rail by window size. `ListDetailPaneScaffold` was tried and not kept: on an emulator it lost taps in a device's Activity after scrolling in about half the runs, and the Back key needed two presses, so devices keep the hand-built split at ≥ 840 dp. |
| Android integrations | Done: received files saved to Downloads/OneConnect via MediaStore (option to keep them private); notification actions Open, Share, Copy, Open link and Accept/Decline; Direct Share target per device; app shortcuts (Send clipboard, Add device); Send clipboard and Pause connections Quick Settings tiles; target and compile SDK 37, so the Android 17 local-network permission flow is live (asked before connecting, status and Fix in Settings). **Not verified:** Tailscale ranges under the local-network permission need a device on Android 17. |
| Engine features | Done: ask before receiving (`files` = allow / ask / block, `fileWaiting` protocol message gated by the `files.ask` capability, 110 s answer window); send later for text, links and clipboard (sealed outbox, sent on reconnect, expires after 7 days); send later for files through desktop/Android session queues (paired offline devices, seven-day expiry for unsent files, cancellation, Android SAF read grants; queue clears on process exit and UI explains this); Activity history kept across restarts (7-day default, until restart / 7 / 30 days, clear), sealed with ChaCha20-Poly1305 under a key derived from the device identity key, clipboard never stored; trust profiles through the pairing step; grant requests and Test connection from Phase 1. On Linux the identity key file is sealed with ChaCha20-Poly1305 under a key held in the Secret Service (GNOME Keyring, KWallet); older plain keys are sealed on next start, and sessions with no Secret Service keep the private file. |
| Gate | Automated: WCAG 2.2 AA checks pass on the main desktop screens (axe-core) and Android screens at phone and tablet width (Accessibility Test Framework; it found and we fixed an unlabelled Add device button and a 32 dp sheet handle); step counts for each §3.2 task are asserted through the real screens on both platforms and meet the targets (Android opens a received file in 2 taps in the app, 1 from the notification); the Android UI suite passes on an API 36 emulator; Linux builds, tests and the Secret Service path pass on Ubuntu. **Waived by owner, 28 Oct:** participant usability/SUS, observed participant timings/step counts and manual accessibility passes; no participant or assistive-technology results are claimed. **Other platform checks remain unverified:** the Android 17-specific permission flows and desktop notification clicks on real Windows and GNOME/KDE sessions. |

### Phase 3 — Daily-use parity (XL)

Ring, Lock, Media both ways with Volume, Pause media during calls, Notifications (reply, actions, filters), Quick actions, Keep awake, Touchpad and Keyboard (phone → PC), Presenter, Shared folders and Browse files, Photos and Recent photos, Instant screenshots, Signal and phone status, Clipboard images and history, Proximity lock, Open on device, Widgets.

**Gate:** each feature has its direction-specific integration test and permission-denial test in the ledger; physical-device checks per `docs/VALIDATION.md` practice.

#### Phase 3 progress

28 Oct desktop follow-up: the running native host and resource daemon were stale, explaining the six-grant parser errors despite the current interface showing Phase 3 switches. Rebuilt components must be refreshed together. All 18 permission settings now pass native decoding, real daemon dispatch, enable/disable and restart-persistence checks with disposable peers. Window stream replacement/cleanup now releases IPC slots, and shutdown draining preserves queued goodbye reasons. These checks verify permission wiring and lifecycle; the physical actions below still need their direction-specific device pass. See `HANDOFF.md` and `docs/VALIDATION.md` for the evidence.

The unlocked Windows visual pass confirms the current phone connected with battery and live latency, and Ring/Lock/Keep awake/Open links/Input/Commands enabled without parser errors. No physical action was triggered by that inspection; the wider Phase 3 device gate remains open.

| Item | Status |
| --- | --- |
| Device actions (engine) | Done: `Action`/`ActionState` protocol messages, sent only to devices that list the action as a capability, so older builds never see them; grants `ring`, `lock`, `awake` owned by the device that acts; rings and keep-awakes in the snapshot on both sides; everything ends on stop from either side, grant revocation or disconnect. Grant requests for features a peer doesn't list are refused locally, and unknown requests from newer builds are ignored instead of ending the session. |
| Ring | Done, both ways. Default on for "My device". Desktop: Ring / Stop ringing quick action, app-wide banner and native notification with Stop; the daemon plays the system alarm and stops at 30 s. Android: alarm-stream ring through silent mode, Stop in the notification and an in-app dialog, 30 s limit. Verified on two real Windows daemons (ring, auto-stop, both sides clear) and the Android emulator suite. |
| Lock | Done, phone → PC, default off. Verified by engine tests and the daemon build on Windows and Linux; not locked live (it would lock the test session). |
| Keep awake | Done, phone → PC, default off. Verified on Windows: display-required is set while kept awake and cleared on Let it sleep and when the asking device disconnects. |
| Proximity lock | Done, per device and local only ("Lock this PC automatically"): the PC locks when the phone disconnects, unless the phone paused connections. |
| Open on device | Done, behind "Open links you send" on the receiving device: web links only (http/https, no control characters), opened in the default browser. |
| Phone status | Done: signal, network, free storage and ringer, shared by a phone that allows "See your phone status" (on for your own devices) and shown under its name. |
| Channels (engine) | Done: `crates/core/src/channel.rs` carries features whose payloads only platforms understand. A channel is used only with a device that lists it, each belongs to one grant, shared state goes only to allowed devices and is dropped when the grant or device goes, and requests reach the platform saying whether this device allowed the sender. |
| Media both ways, Volume | Done: phone media is shared through notification access and controlled from the PC; volume and mute both ways under "Control your media and volume". Verified live between two daemons on Windows (read and set). |
| Pause media during calls | Done, per phone on the PC, needing media control: pauses on ringing or a call (Android audio mode, no phone permission) and resumes after. |
| Notifications | Done, phone → PC: Notifications tab and native notifications, inline reply, actions, Dismiss, per-app "Don't share". PC → phone notifications remain (Windows offers no unpackaged listener). |
| Quick actions | Done: Lock, Sleep, Shut down, Mute and the person's own commands (Settings), run by id only behind "Run quick actions". |
| Touchpad, Keyboard, Presenter | Done, phone → PC behind "Use the touchpad and keyboard": Windows `SendInput`, Linux `xdotool`. |
| Shared folders, Browse files | Done, PC → phone: folders chosen in Settings, browsed and downloaded with paths kept inside them. Verified live (roots and a download). |
| Photos, Recent photos, Instant screenshots | Done, phone → PC: newest photo thumbnails for devices allowed "See your recent photos", copied with a click; new screenshots sent to devices set to receive them. |
| Clipboard images and history | Done: images over the shared clipboard both ways (PNG file, announced first); Clipboard history in Activity on the PC. |
| Widgets | Done: Android home-screen device widget (status, battery, Send clipboard, Ring); Ring in the desktop tray's device menu. |
| Checks | Prior Windows/Linux and Android evidence remains as recorded. The 28 Oct Windows follow-up passes 94 core, 15 daemon, 3 IPC and 29 native host tests; desktop 155 tests and production build; formatting and strict Clippy for affected packages. Includes all 18 grants, native capability coverage, 40 quiet subscription replacements and a pending-goodbye-writer regression. Android and Linux were not rerun in this follow-up. Notification access, media sessions, photo access, call pausing and input still need the `docs/VALIDATION.md` physical-device pass. |

### Phase 4 — Advanced parity (XL)

Messages, Calls and Contacts (Play policy review), Drawing tablet, Shared mouse & keyboard, PC → phone keyboard, Remote control (TV layout), Bluetooth connection, Device groups, Automations, Guest sharing, Focus sync, resumable folder transfers (if not completed earlier).

**Dropped by owner, 29 Oct 2026:** the KDE compatibility adapter. OneConnect devices do not talk to KDE Connect devices; KDE rows in the ledger are a feature checklist, not a protocol target.

**Gate:**

- Remaining KDE rows implemented, or documented with the OS or store restriction that blocks them.
- Each feature has its direction-specific integration test and permission-denial test in the ledger.
- Guest sharing and any Android accessibility-service path have a security review before release.
- Physical-device checks per `docs/VALIDATION.md` for input, pen, Bluetooth and telephony.

**Status, 29 Oct 2026:** every item below is built (branch `phase-4b`). Still open for the gate: the security reviews of guest sharing and the remote-control service, and the physical-device checks; items marked **Not built** in the table are documented limits or decisions.

#### Phase 4 plan

Planned 29 Oct 2026. Foundations come first because several features depend on them; policy-heavy telephony comes last because it waits on a distribution decision.

| # | Work | Scope | Depends on | Size |
| --- | --- | --- | --- | --- |
| 4.0 | **Ledger re-audit** | **Done 29 Oct.** `findthisdevice`, `findremotedevice` and both `ping` rows were already covered by Ring and Test connection; KDE protocol and `mmtelephony` are marked not planned; every remaining row names the Phase 4 or 5 item that closes it. | — | S |
| 4.1 | **Transport-neutral sessions** | **Done 29 Oct.** `run_session` is generic over any reliable byte stream under the same TLS and pinned identity, and takes a `Link` instead of a socket address: IP links still teach the engine an address to redial and set `via` to lan/tailscale; other links leave saved addresses alone. `a_session_over_a_non_ip_stream_pairs_and_talks_without_learning_an_address` pairs two engines over an in-memory stream and exchanges a message. Bluetooth (4.11) adds its own `Link` variant and listener. | — | M |
| 4.2 | **Resumable folder transfers** | **Part 1 done 29 Oct: resume.** With a device that lists `files.resume`, an interrupted file keeps what arrived on the receiver (a fixed hidden `.part` per sender and content), the sender's row shows "waiting for the device" for up to 10 minutes and the file goes again when the device returns; the receiver answers `FileResume` with its offset, the sender skips ahead, and the whole file is hashed again before publishing. Survives a receiver restart. Kept prefixes expire after 7 days and go when the device is forgotten. Tests: `resume_tests.rs` (restart mid-transfer gives an identical file; cancelling while waiting never resumes; a damaged prefix fails the integrity check and is not published; forgetting removes prefixes). **Part 2 engine done 29 Oct: folders** (design below; `folders.rs`, `folders_tests.rs`: structure kept, a clash becomes `Holiday (1)`, one question for the whole folder, refused by devices without `files.folders` or with files blocked, paths cannot leave their folder; a folder resumes from the files already received while the receiver keeps running). **Platforms 29 Oct:** the desktop sends folders (Send folder on the device page and in the command palette, or drop a folder) and receives them (Activity shows the folder once; files open by their path; one notification); Android receives them into `Download/OneConnect/<folder>/…` and shows and notifies once. **Emulator 29 Oct:** a folder to the real Android engine kept its structure and contents, and a 64 MiB file cut mid-transfer resumed from 17.4 of 64 MB and arrived identical (`test-android-peer.mjs --folders-and-resume`). **Sends outlast the sender, 29 Oct:** files and folders sent to a device that can resume are kept, sealed, in `sends.bin` until they end; after a sender restart their rows wait for the device and the send continues from what the receiver kept (`sends.rs`; tests: restart mid-transfer, restart while the receiver is away, cancel a restored send, forget the device). Sources that are gone are not restored, so Android's staged copies (cleared when the app stops) don't come back as failures. **Folders from Android, 29 Oct:** Send folder on a device that takes folders copies the picked tree (up to 10,000 files, 16 levels) into the app's cache and sends it with its structure (`OutgoingTrees.kt`, FFI `sendFolder`). **Not built:** Android sends that survive an app restart — staged copies are cleared when connections stop, so a restarted app doesn't resend them (by design: content URIs can't be reopened safely after a restart). Not yet on real devices. | — | L |
| 4.3 | **Device groups** | "My devices" plus named groups; Send to a group; per-feature routing (for example phone notifications only on the PC used most recently). Revoked or removed devices drop out of every group. **Engine done 29 Oct** (`groups.rs`, `groups_tests.rs`): groups are this device's own, sealed in `groups.bin`, never sent to others; paired members only; unique names under the 1–64 character rule; "It's mine" can add a device to My devices; text, links and the clipboard go to every member (offline members get them on connect); files go now to connected members and wait for the others while this device runs; forgetting a device removes it from every group. Daemon actions: `create_group`, `rename_group`, `set_group_members`, `delete_group`, `add_to_my_devices`, `send_text_to_group`, `send_to_group`. **Desktop done 29 Oct:** a Groups section in the sidebar (New group), a group page to rename or delete it, tick its devices and send text, links or files to all of them; "It's mine" at pairing adds the device to My devices; checked by app tests and the axe accessibility pass. **Android screens:** built (`Groups.kt`). **29 Oct:** folders to offline members wait and go when the device returns (`queue_folder`; `groups_tests::a_folder_for_an_offline_member_waits_and_arrives_when_it_returns`). **Per-feature routing:** "Show its notifications only while I'm using this PC" (local `notesWhenActive`): a PC idle for 5 minutes (Windows `GetLastInputInfo`, GNOME's idle monitor; unknown counts as in use) doesn't pop up that phone's notifications, so with several PCs they appear where the person is; the Notifications tab still lists them (host test). | — | M |
| 4.4 | **PC → phone keyboard** | **Done 29 Oct.** The OneConnect keyboard (`RemoteKeyboard.kt`, an input method the person turns on and chooses) types what a PC sends into the focused field, Unicode text and the shared named keys, and tells allowed PCs whether it is ready. The phone grants it as "Type on this phone" (the `input` grant, off by default); settings offer Android's keyboard settings when it isn't on. The desktop shows a Type on … pad for any device that allows typing (phones, and other PCs through their existing input support). The window may send only text and named keys on `input`, never pointer moves or clicks. Tests: desktop app and key-mapping tests, Android unit tests. Not yet tried on a device. | — | M |
| 4.5 | **Remote control (TV layout)** | PC → phone or Android TV: D-pad, Back, Home, media keys and a pointer. Needs an Android accessibility service for system navigation, so it is gated on decision B. **Done 29 Oct** (`RemoteControl.kt`): an accessibility service, off by default, turned on from the `input` grant's settings after a prominent-disclosure dialog; it reads no window text. It handles the existing `input` messages when the OneConnect keyboard isn't typing: Back/Home/Recents/Notifications as global actions, arrows and OK as D-pad moves (Android 13+ global D-pad actions, focus search before that), media and volume keys, text into the focused field (`ACTION_SET_TEXT`), and a pointer (`move` shows a small cursor overlay, `click` taps or long-presses, `scroll` swipes, `tap` hits a spot). Phones list `input.remote` and share `input`/`remote` `{ready}`. The desktop shows a Remote pad (D-pad, system buttons, media keys, a touch area) for such a device. Tests: desktop app test, Android `RemoteControlTest`. **Security review before release** (with 4.10). Not yet tried on a phone or Android TV. | 4.4, decision B | M |
| 4.6 | **Drawing tablet** | Tablet → PC pen with pressure and tilt over a new `pen` channel under the `input` grant. Windows synthetic pointer injection (pen type); Linux uinput with a udev rule shipped in the deb and rpm, or libei where the compositor offers it. **Done 29 Oct.** Engine: `pen` channel (grant `input`); PCs and Android list it. Android: a Drawing tablet page for a PC that allows input (`PenTablet.kt`), its area shaped to the PC's screen (`pen`/`screen` from the PC), stylus and eraser with pressure, tilt (converted to per-axis degrees) and barrel button, hover, historical samples batched every 8 ms (≤ 64 per message); a finger draws only until a stylus is seen. PC (`crates/daemon/src/pen.rs`): samples bounded and checked, then a synthetic pen pointer on Windows (`CreateSyntheticPointerDevice`/`InjectSyntheticPointerInput`, pressure 0–1024, tilt) or a uinput tablet on Linux (`OneConnect pen`: pen/eraser tools, touch, stylus button, pressure, tilt, direct). The deb and rpm install `70-oneconnect-uinput.rules` (uaccess for the active seat); without access the tablet is told how to fix it. A stroke silent for 2 s is lifted. libei was not used: no compositor exposes tablet tools through it yet. Tests: daemon sample bounds, Android `PenSampleTest`. Not yet tried with a real stylus or on a GNOME/KDE session. | — | L |
| 4.7 | **Shared mouse & keyboard** | PC ↔ PC: the pointer crosses screen edges. Windows low-level hooks and `SendInput`; Linux X11 XTest, and on Wayland the InputCapture portal with libei (GNOME 46+, Plasma 6.1+). A reclaim hotkey, release on disconnect and no stuck modifiers. An Android tablet as receiver reuses 4.5's accessibility service. **Done 29 Oct for Windows as the controlling PC.** Device settings › Automations: "Share this PC's mouse and keyboard" puts one device to the left, right, above or below (kept as `share` in `pc-settings.json`; needs the device to allow this PC `input`). `crates/daemon/src/share.rs`: low-level mouse and keyboard hooks on their own thread; pushing past that edge of the whole desktop parks the local cursor and drives a virtual cursor on the other screen (its size from its `pen`/`screen` state), sent as absolute `moveTo` so acceleration can't drift; buttons, wheel and physical keys follow (`button`, `scroll`, `keyCode` with web `code` names, `keymap.rs`); phones and tablets get `text` and named keys instead. Moving back past the edge, Ctrl+Alt+Esc, or the device going offline or withdrawing `input` returns control; keys held before crossing are released locally, and the receiver lets go of everything held (`release`, tracked in `channels::with_held`). Injected input is ignored by the hooks. Receivers: Windows (`SendInput`, absolute moves, extended keys), Linux X11 (`xdotool` mousedown/keydown/absolute mousemove), Android tablets through `RemoteControl` (absolute cursor; button down/up becomes a tap, long-press or drag). Tests: crossing and return geometry, phone vs PC messages, settings, input checks and held-key release, key table, desktop setting test. **Not built:** a Linux PC as the controlling side (needs the InputCapture portal + libei, or X11 grabs) and Wayland receivers (xdotool is X11-only). Not yet tried across two real PCs. | 4.5 for tablet | XL |
| 4.8 | **Focus sync** | **Phone → PC done 29 Oct.** The phone adds Do Not Disturb to its phone status (sent only to devices listing `status.dnd`; older ones get the status without it). A PC with the local automation Follow its Do Not Disturb pauses OneConnect's own notifications while the phone is in DND; on GNOME the daemon also turns system banners off and puts them back (`crates/daemon/src/focus.rs`). Platform limits: Windows has no public Focus API and KDE needs a held D-Bus inhibition, so there only OneConnect's notifications pause; PC → phone needs Android's notification-policy access and a new grant, not built. | — | M |
| 4.9 | **Automations** | **Done 29 Oct.** Local per-device presets under an Automations heading in device settings on both apps, never sent as grants: Lock this PC when it leaves (Proximity lock), Pause media during its calls, and the new Tell me when its battery is low (one notification per drop below 15% while discharging; desktop host and Android service). "Start shared clipboard when it connects" was not added: synced clipboard is already a lasting per-device setting. Tests: engine (local, not a grant), host notification rules, Android rules. | 4.3 helps | M |
| 4.10 | **Guest sharing** | **Built 29 Oct; needs its security review before release.** Settings › Receive from anyone nearby opens a 10-minute window (desktop and Android; desktop shows a banner with Stop). A device that isn't paired connects with `guest` in its hello and is never trusted: no pairing request or trust record, no grants, no shared state; it may only offer files, each always asked about and named as not paired; any other message ends it; closing or expiring the window ends every guest session and its offers. A paired device can't come in as a guest. The desktop sends as a guest from Nearby (Send a file … as a guest). `guest.rs`, `guest_tests.rs`. **29 Oct:** Android sends as a guest too (Nearby › Send as guest; the file is staged and sent with FFI `sendAsGuest`). **Text from guests: not offered, by decision** — guests may only offer files so everything from a stranger is asked about first; accepting text would show unrequested words and links with no question. | 4.2 for large files | M |
| 4.11 | **Bluetooth connection** | A fallback transport when there is no IP path: RFCOMM on Android, Windows (Winsock `AF_BTH`) and Linux (BlueZ). Same identity, TLS and grants as Wi‑Fi; large files stay on Wi‑Fi unless the person chooses otherwise. **Done 29 Oct.** Engine (`bluetooth.rs`): `Link::Bluetooth` (no address learned, `via` = bluetooth), `attach_bluetooth` runs the usual TLS session over any stream the platform opened, and `bluetooth_bridge` hands Android's Java sockets over through a one-time loopback port guarded by a 32-byte token (constant-time check; anything else is dropped). A Wi‑Fi session always beats a Bluetooth one for the same device, on both sides; files over 32 MiB are refused over Bluetooth with "waits for Wi‑Fi". Android (`BluetoothLink.kt`): Settings › Bluetooth when there's no Wi‑Fi (asks `BLUETOOTH_CONNECT`), listens on RFCOMM with a service record for the shared UUID and bridges each connection. PCs (`crates/daemon/src/bluetooth.rs`): while any paired device is offline, every 30 s dial up to 16 OS-paired Bluetooth devices by the UUID — Winsock `AF_BTH` on Windows, BlueZ `RegisterProfile` + `Device1.ConnectProfile` over D-Bus on Linux. Both apps say "Connected · Bluetooth". Tests: Bluetooth stream pairs and talks without an address, large files held back, the bridge refuses a wrong token, Wi‑Fi kept when Bluetooth arrives; UUID consistency on Android and Windows. "Large files over Bluetooth anyway" is not offered. **Pairing without any network, 29 Oct:** PCs now listen too (Windows RFCOMM server registered with `WSASetService`; BlueZ profile without a role, so it both listens and dials) and have Settings › Bluetooth (on by default). Add device on both apps lists the devices paired in the system's Bluetooth settings with Connect; the new pairing request opens its code check by itself. **Tried on real hardware 29 Oct** (`scripts/test-bluetooth-pairing.mjs` and a phone-side run): a brand-new desktop identity bound to loopback only paired with a Xiaomi 17 Pro Max over Bluetooth and delivered text, and the phone added the PC from Add device › Over Bluetooth. That run found and fixed two bugs: Android's default loopback is `::1` while the bridge listens on 127.0.0.1, and the after-pairing "Choose what to share" step crashed on grants it has no label for. | 4.1 | L |
| 4.12 | **Messages, Calls and Contacts** | Contacts (names wherever they help); Calls (caller, mute ringer, missed calls); Messages (conversations, search, MMS images, reply). Google Play restricts SMS and call-log permissions to default handler apps, so the scope depends on decision A. Linux ModemManager (`mmtelephony`) is documented as out of scope unless requested. **Play-safe part done 29 Oct** (`Telephony.kt`): with no SMS or call-log permission, the phone's shared notifications now say what they are (`kind`: call, missedCall or message); a call's ongoing notification is shared too, with `callType` incoming/ongoing; conversations carry their title, whether they're a group, and their last 8 messages from MessagingStyle (sender, text, time, and whether a picture was sent). Optional **Show contact names** (`READ_CONTACTS`, asked from the notifications grant's settings) puts the saved name in `person` when a call or message shows only a number; contacts never leave the phone. The phone lists `notifications.calls` and answers `notifications`/`silence` (allowed devices only) by switching a ringing phone to vibrate and back when the call ends. Desktop: a call bar on the device page (who's calling, the dialer's own Answer/Decline/Hang up, Silence), a Messages tab (one card per conversation, reply through the messaging app's reply action), missed calls in Notifications; the host notifies once when a call starts ringing and again whenever a conversation gets a new message. Tests: Android `TelephonyTest`, desktop app test, host notification test. **Remaining:** message search and history beyond what the notification holds, MMS pictures on the PC (needs the image URI read under the listener), contact lookup when placing calls, Android-side screens for another phone's calls; a device pass for dialer and messaging apps (`docs/VALIDATION.md`). | decision A | XL |
| 4.13 | **Phase 3 gaps found by the re-audit** | PC → phone notifications from Linux (session-bus capture with app filters), shown on the phone; Windows offers no notification listener to unpackaged apps, so that direction is documented as an OS restriction. Folders shared from the phone (browse a phone's chosen folders from the PC, mirroring Phase 3's PC-side Shared folders). **Done 29 Oct.** *Linux PC → phone:* the daemon watches the session bus (`dbus-monitor` on `Notify`, only while a device may see them) and shares other apps' notifications on the `notifications` channel like a phone does (`crates/daemon/src/notes.rs`: markup stripped, OneConnect's own skipped, an app's repeated title updates in place, at most 20 for 30 minutes each). Linux PCs list `notifications.share`, and device settings offer "See your notifications" there. The phone shows them as Android notifications (`PcNotifications.kt`); swiping one away dismisses it from the PC's list and "Don't show …" asks the PC to stop forwarding that app (kept in `pc-settings.json` as `mutedApps`). Windows offers unpackaged apps no notification listener, so Windows PCs share none (OS restriction). *Phone folders:* Settings › Shared folders on Android adds folders with the system folder picker (persisted read access); devices allowed to browse this phone's files get their names (`folders`/`roots`) and may list and download (`PhoneFolders.kt`: paths walk by name inside the chosen folder, `..` refused). A listing comes back as channel state `listing:<request>` so the desktop window can read it from its snapshot; the newest 4 are kept. The desktop shows a Shared folders tab for such a phone (`PhoneFolders.tsx`). Tests: daemon `notes` parser/forwarding/replacement tests; desktop tests for the Linux-only grant and for browsing and downloading. Not yet on a GNOME/KDE session or a device. | — | M |

**Decisions (made 29 Oct 2026 by the implementing agent while the owner was away; the owner may revisit):**

- **A. Telephony distribution: one Play-safe build first.** Contacts (`READ_CONTACTS`, opt-in), Calls from phone-state and call notifications, and Messages built on the messaging apps' notifications (reply through the notification's own reply action, which Phase 3 already uses). No `READ_SMS`/`SEND_SMS`/call-log permissions, so no Play exception is needed and nothing blocks release. Full conversation history (a sideloaded flavour with SMS access) is deferred and stays possible because the channel payloads do not change. *Why:* ships the common case (see and answer texts and calls on the PC) without a store review that could stall the whole app.
- **B. Android accessibility service: build it, off by default, behind its own disclosure.** It is the only way to deliver remote control and a tablet as a shared-mouse receiver. It lives in its own setting with Play's prominent-disclosure screen, is never needed by any other feature, and 4.4 (the keyboard) uses an input method instead. *Why:* the features are core to Phase 4, and isolating the service keeps the rest of the app unaffected if review asks for changes.
- **C. Linux input: portals and libei on Wayland, XTest on X11, uinput only for the pen.** Pointer and keyboard sharing use the InputCapture/RemoteDesktop portals and libei, so no root-owned device access is needed. The drawing tablet needs pressure and tilt, which only uinput provides today, so the deb and rpm ship a udev rule granting the active seat access to `/dev/uinput` and the pen stays off until the person enables it. *Why:* least privilege for the common features; the one feature that needs more asks for it explicitly.

**Suggested start:** 4.0, then 4.1 and 4.2. They touch different parts of the engine and can run side by side.

##### 4.2 part 2 design: sending folders

- **One decision per folder.** The sender first sends `FolderOffer { id, name, files, size }`. The receiver answers it exactly as a file offer: accepted automatically, asked once ("Pixel 9 wants to send Holiday, 24 files, 310 MB"), or refused. Each file then travels as `FolderFile { id, folder, path, size, sha256 }` and is accepted without asking again because its folder was accepted. Files still resume individually.
- **Structure without escape.** `path` is relative with `/` separators; every segment passes the same checks as a file name (no `..`, no reserved or control characters), at most 16 levels and 10,000 files. The receiver creates one new folder per offer in its receive folder (`Holiday`, or `Holiday (2)` if that exists) and never writes outside it. Symbolic links and special files are skipped by the sender.
- **Activity shows the folder.** Each file is a transfer row with `folder` set to the folder offer's id and `fileName` set to its path inside the folder, so the apps can show one folder entry with combined progress and expand it.
- **Opt-in per platform.** Only devices that list `files.folders` are offered folders. A platform adds it once it can open files in subfolders: the desktop (Open, Show in folder) and Android (saving into `Download/OneConnect/<folder>/…` with the same relative path).

### Phase 5 — Beyond (XL)

Second screen, Phone camera, Phone screen, Remote connections, Share by link, Browser extension, CLI send automation, Photo backup and folder sync.

**Gate:** per-feature feasibility gates already listed in `docs/IMPLEMENTATION_PLAN.md` (consent, visible session, stop action, relay authorisation, conflict handling).

---

## 15. How we will measure success

| Measure | Today (estimated from code) | Target |
| --- | --- | --- |
| Steps: send clipboard | 5 (desktop), 3 (Android) | 1 |
| Steps: send files | 3 + picker | 0 (drop) or 1 + picker |
| Steps: open a received file | n/a (desktop), 6 (Android) | 1 |
| First pairing, median time | Not measured | < 45 s; ≥ 95% completion (existing plan target) |
| Rename visible on peer (p95, LAN) | Minutes, or until reconnect | ≤ 300 ms |
| Offline shown when a device sleeps, pauses or leaves Wi‑Fi | Up to 75 s (read timeout), with no reason given | ≤ 1 s with a goodbye message; otherwise ≤ 15 s (PC) / 45 s (idle phone) |
| Reconnect after a desktop restart, without mDNS | Fails when the other device is the one that dials, until mDNS or a manual reconnect | ≤ 3 s |
| Pause sent from the phone reaches the PC player | Up to 500 ms queue wait, plus process launches on Linux | ≤ 150 ms |
| Desktop idle CPU and wakeups | Polling every 0.5–2 s | Lower than today; within the existing 0.5% budget |
| WCAG 2.2 AA | Several failures ([3.5](#35-accessibility-findings)) | Automated pass plus a manual pass on three screen readers |
| System Usability Scale (moderated tests) | Not measured | ≥ 80 |

**Phase 2 acceptance decision, 28 Oct 2026:** the owner waived the participant usability round, its SUS/time/observed-step targets and manual accessibility passes because participants are unavailable. The targets above remain design goals for future evaluation, not measured results or current Phase 2 blockers. Automated accessibility and step-count checks remain in force. This decision does not waive Phase 3 device validation or unrelated security, platform and release checks.

**Original usability-round design (waived for Phase 2):** 6–8 participants per round, half desktop-first and half phone-first, including at least one screen-reader user and one keyboard-only user.

Six key tasks:

1. Add a phone.
2. Send a photo from the phone to the PC.
3. Send a link from the PC to the phone and open it.
4. Ring the phone.
5. Let the phone browse one PC folder.
6. Forget a device.

Record completion, time, errors and comments. Compare against the current build to prove improvement, following the repository's "measure, don't claim" practice in `docs/COMPETITORS.md`. Telemetry stays off by default, so measurement uses lab sessions and opt-in diagnostics only.

---

## 16. Decisions needed and risks

| # | Decision or risk | Recommendation |
| --- | --- | --- |
| 1 | **Skip code comparison after a QR scan** (one-tap "Add Pixel 9?" on the showing device) | **Decided (26 Oct 2026): adopt.** A security review of the final implementation is still required before release; the QR already pins identity and proves screen access. Residual risk: someone who photographs the code during its 2-minute life could be approved by mistake. Mitigations: the prompt shows the device's name and type, and the owner's own scan then fails visibly. |
| 2 | **Short typed pairing codes** need a PAKE | Use a reviewed CPace or SPAKE2 crate bound to the TLS exporter; keep the 10-digit comparison until then |
| 3 | **Default-on Personal features for "My device"** (clipboard, media, battery) | **Decided (26 Oct 2026): adopt.** one explicit choice at pairing, visible and reversible. Keep Sensitive features off. |
| 4 | **Activity history persistence** (content at rest) | **Decided (26 Oct 2026): adopt.** 7-day default, encrypted with the platform key store, clipboard excluded unless history is on |
| 5 | **Protocol v5 breaks alpha compatibility** | Acceptable in alpha (v4 already required lockstep updates); note it in the release notes |
| 6 | **Android 17 target SDK** requires `ACCESS_LOCAL_NETWORK` | Build the permission flow before raising the target; test Tailscale ranges |
| 7 | **Google Play policy** for SMS, call log and accessibility-based control | Plan APK-first features, apply for exceptions, label clearly |
| 8 | **Wayland clipboard and input** differ by compositor | Probe capabilities at runtime; publish a tested-compositor list |
| 9 | **Windows toast actions and modern context menus** need app identity | Create the shortcut and AUMID in NSIS now; evaluate sparse packaging later |
| 10 | **Two UI codebases drift** | Shared tokens and strings packages, shared component names and a cross-platform screenshot review per release |
| 11 | **Stable port conflicts** with other software | Saved fallback range; show the actual port in Settings and the QR code |
| 12 | **Scope**: KDE parity plus 28 additions is large | Ship by phase with gates; do Phase 0 and Phase 1 first, since they fix the reported problem and underpin everything else |

---

## Appendix A: change map

Indicative; the exact list will be settled per phase.

| Area | Files | Change |
| --- | --- | --- |
| Protocol | `crates/core/src/protocol.rs` | v5 messages: `profile`, `capabilities`, `grants`, `grantRequest`, `bye`, `delivered`/`opened`, `ping`/`pong` with nonce; ALPN `oneconnect/5` |
| Engine | `crates/core/src/lib.rs`, new `crates/core/src/events.rs` | Revisioned store and broadcast; profile handling and persistence; mDNS name/removal handling; presence, liveness and reconnect; send-later queue; grant enforcement and announcements |
| Models | `crates/core/src/models.rs` | `revision`; `Peer` gains device type, presence, path, RTT, grants both ways, capabilities and persisted `lastSeen`; event types; stable port default |
| Daemon | `crates/daemon/src/lib.rs`, `main.rs`, `clipboard.rs`, `media.rs`, `battery.rs` | `subscribe` stream; persistent client; network and sleep listeners; event-driven providers |
| JNI | `crates/android-ffi/src/lib.rs` | `awaitEvents`; new actions |
| CLI | `crates/cli/src/main.rs` | `devices`, `send`, `clipboard send`, `ring` |
| Desktop host | `apps/desktop/src-tauri/src/main.rs`, `tauri.conf.json`, `capabilities/main.json`, `permissions/commands.toml`, `windows/hooks.nsh` | Subscription task and Channel; tray; notifications; autostart; single instance; deep links; global shortcuts; drag and drop; window lifecycle; firewall rule and AUMID shortcut |
| Desktop UI | `apps/desktop/src/*` | New shell (Sidebar, DeviceList, DevicePage, Activity, Composer, AddDevice, DeviceSettings, Settings, CommandPalette); external store replaces `use-service.ts` polling; tokens replace `styles.css` values |
| Android UI | `apps/android/app/src/main/java/app/oneconnect/android/*` | Navigation host; Devices, Device, Activity, Settings, AddDevice and DeviceSettings screens; event reducer in `ConnectionRepository.kt`; `ConnectionService.kt` without polling; tiles, shortcuts, widgets, share targets; MediaStore saving; permission flows |
| Android manifest | `AndroidManifest.xml` | `ACCESS_LOCAL_NETWORK` (when targeting 37); tile services; share-target metadata; widget receiver |
| Shared | new `packages/design-tokens`, `packages/strings` | Token and string sources with generators and CI checks |
| Docs | `docs/DESIGN.md`, `docs/ARCHITECTURE.md`, `docs/FEATURES.md`, `README.md` | Updated as each phase lands; the ledger changes only with verified results |

## Appendix B: sources

**KDE Connect**
- [KDE Connect home](https://kdeconnect.kde.org/)
- [KDE Connect userbase: features and troubleshooting](https://userbase.kde.org/KDEConnect)
- [Desktop plugin tree (GitHub mirror)](https://github.com/KDE/kdeconnect-kde/tree/master/plugins)
- [Android plugin tree (GitHub mirror)](https://github.com/KDE/kdeconnect-android/tree/master/src/main/java/org/kde/kdeconnect/plugins)
- [KDE Connect Android redesign ready for testing (Aug 2026)](https://tintotint.eu/programming/kde-connect2/)
- [KDE Connect on F-Droid (1.35–1.36 notes)](https://f-droid.org/packages/org.kde.kdeconnect_tp/)
- [KDE Connect 1.37.0 listing](https://www.apkmirror.com/apk/kde-community/kde-connect/kde-connect-1-37-0-release/)
- [KDE Connect 1.34.0 notes](https://www.apkmirror.com/apk/kde-community/kde-connect/kde-connect-1-34-0-release/)
- [This Week in KDE Apps, 19 Jan 2026](https://planet.kde.org/this-week-in-kde-apps-2026-01-19-this-week-in-kde-apps/)
- [KDE Connect mailing list: Android tablet as second screen (Jul 2026)](https://mail.kde.org/pipermail/kdeconnect/2026-July/007838.html)

**Other products**
- [Phone Link requirements and setup](https://support.microsoft.com/en-us/windows/apps/phonelink/phone-link-requirements-and-setup)
- [Pureinfotech: deeper Phone Link integration in Windows 11](https://pureinfotech.com/windows-11-new-phone-link-integration-features/)
- [Windows Central: Phone Link integration testing](https://www.windowscentral.com/microsoft/windows-11/microsoft-is-testing-deeper-phone-link-integration-in-windows-11-but-does-anyone-actually-use-it)
- [9to5Google: Android 17 Continue On](https://9to5google.com/2026/05/19/android-17s-continue-on-will-let-you-move-tasks-between-devices-like-apples-handoff/)
- [gHacks: Android 17 Beta Handoff](https://www.ghacks.net/2026/02/17/android-17-beta-introduces-handoff-for-cross-device-app-continuity/)
- [TechRepublic: Quick Share and AirDrop expansion (2026)](https://www.techrepublic.com/article/news-google-air-drop-android-2026/)

**Platform documentation**
- [Android local network permission](https://developer.android.com/privacy-and-security/local-network-permission)
- [wayland-protocols: ext-data-control](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/merge_requests/336)

**Repository baselines:** [docs/FEATURES.md](docs/FEATURES.md), [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md), [docs/COMPETITORS.md](docs/COMPETITORS.md), [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/DESIGN.md](docs/DESIGN.md)
