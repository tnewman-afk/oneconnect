import type { MouseEvent as ReactMouseEvent } from 'react';
import { Menu, MenuItem, PredefinedMenuItem } from '@tauri-apps/api/menu';
import { nativeAvailable } from './service';
import { t } from './i18n';

/** One line of a right-click menu; `false`/`undefined` entries are skipped so callers can write conditions inline. */
export type MenuEntry = { label: string; action: () => void; enabled?: boolean } | 'separator' | false | undefined | null;

/** Shows a native menu at the pointer. Outside the desktop app (tests, browser preview) nothing happens. */
export async function showMenu(entries: MenuEntry[]): Promise<void> {
  const items = entries.filter((e): e is Exclude<MenuEntry, false | undefined | null> => Boolean(e));
  if (!nativeAvailable || !items.some((e) => e !== 'separator')) return;
  const built = await Promise.all(items.map((entry) => entry === 'separator'
    ? PredefinedMenuItem.new({ item: 'Separator' })
    : MenuItem.new({ text: entry.label, enabled: entry.enabled ?? true, action: entry.action })));
  const menu = await Menu.new({ items: built });
  await menu.popup();
}

/** For `onContextMenu`: our menu instead of the browser's. */
export function contextMenu(entries: () => MenuEntry[]) {
  return (event: ReactMouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    void showMenu(entries());
  };
}

function editable(target: EventTarget | null): HTMLElement | null {
  const element = target instanceof Element ? target.closest('input, textarea, [contenteditable="true"]') : null;
  if (!(element instanceof HTMLElement)) return null;
  if (element instanceof HTMLInputElement && !['text', 'search', 'url', 'email', 'password', 'number', 'tel', ''].includes(element.type)) return null;
  return element;
}

/**
 * The browser's own menu (Back, Reload, Inspect…) never appears. Text fields
 * get native Cut, Copy, Paste and Select all; selected text gets Copy;
 * elements with their own menu handle it themselves (see `contextMenu`).
 */
export function installContextMenus(): () => void {
  const onMenu = (event: MouseEvent) => {
    event.preventDefault();
    if (!nativeAvailable) return;
    const field = editable(event.target);
    void (async () => {
      if (field) {
        const menu = await Menu.new({ items: await Promise.all([
          PredefinedMenuItem.new({ item: 'Cut', text: t('menu.cut') }),
          PredefinedMenuItem.new({ item: 'Copy', text: t('menu.copy') }),
          PredefinedMenuItem.new({ item: 'Paste', text: t('menu.paste') }),
          PredefinedMenuItem.new({ item: 'Separator' }),
          PredefinedMenuItem.new({ item: 'SelectAll', text: t('menu.selectAll') }),
        ]) });
        await menu.popup();
      } else if (window.getSelection()?.toString()) {
        const menu = await Menu.new({ items: [await PredefinedMenuItem.new({ item: 'Copy', text: t('menu.copy') })] });
        await menu.popup();
      }
    })();
  };
  // Browser keys that make no sense in an app: reload, print, find, developer tools.
  const onKey = (event: KeyboardEvent) => {
    const ctrl = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (event.key === 'F5' || event.key === 'F12' || event.key === 'F7' || (ctrl && ['r', 'p', 'f', 'g', 'j', 'u'].includes(key) && !event.altKey) || (ctrl && event.shiftKey && ['i', 'j', 'c'].includes(key))) {
      if (import.meta.env.PROD) event.preventDefault();
    }
  };
  document.addEventListener('contextmenu', onMenu);
  document.addEventListener('keydown', onKey, true);
  return () => { document.removeEventListener('contextmenu', onMenu); document.removeEventListener('keydown', onKey, true); };
}
