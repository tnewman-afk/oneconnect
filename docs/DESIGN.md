# Interface

Both apps share one look, defined in `packages/design-tokens/tokens.json` and generated for each platform by `node scripts/generate-shared.mjs`.

**Colour.** Near-black page, slightly lighter cards, off-white text and buttons. There is no accent colour. Only a status is coloured: a green dot for connected, red for a failure, an amber banner for something to act on. `apps/desktop/src/tokens.test.ts` fails if another token gains a hue, or if text drops below 4.5:1 (control borders 3:1). Both apps open dark; Light and Match system are in Settings.

**Shape.** Cards have a one-pixel border and a 14 px radius. Rows that belong together share one card, with a line between them. Buttons have a 9–10 px radius: one filled button per view, the rest outlined or grey. A few exclusive options are a segmented control; a tab is underlined; the current destination on a phone is simply brighter. No gradients, glows, tinted icon squares or decorative motion.

**Type.** Geist, bundled in both apps (SIL OFL 1.1, `apps/desktop/public/licenses/Geist-OFL.txt`). 12 px is the smallest size.

**Devices** are line drawings by type; the screen is lit while the device is connected. The words beside it always say the same.

**Desktop layout.** A device fills the window: its name, actions and tabs stay in place, the conversation scrolls, and the message box is always in reach. Numbers, what is playing and recent photos sit beside it, or above it in a narrow window. Scrollbars are a slim thumb shown only while the pointer or keyboard is in the area.

**Motion** explains a change: a page opening, a switch moving, progress. Both apps have a reduced setting and follow the system's.

**Words** are concrete: Send clipboard, Forget device, Try again. Say what is happening and what the person can do. Every string lives in `packages/strings/en.json`.

To look at the desktop interface over sample devices, run `npm run dev` in `apps/desktop` and open `/preview.html` (`?state=empty`, `offline` or `requests`). `ShowcaseTest` draws the Android screens in both themes.
