import { afterEach, describe, expect, it, vi } from 'vitest';

const popups: string[][] = [];
vi.mock('./service', () => ({ nativeAvailable: true }));
vi.mock('@tauri-apps/api/menu', () => ({
  MenuItem: { new: vi.fn(async ({ text, enabled }: { text: string; enabled: boolean }) => ({ text: enabled ? text : `(${text})` })) },
  PredefinedMenuItem: { new: vi.fn(async ({ item, text }: { item: string; text?: string }) => ({ text: text ?? item })) },
  Menu: { new: vi.fn(async ({ items }: { items: Array<{ text: string }> }) => ({ popup: async () => { popups.push(items.map((i) => i.text)); } })) },
}));

const { installContextMenus, showMenu } = await import('./contextMenu');

afterEach(() => { popups.length = 0; document.body.innerHTML = ''; });

describe('native right-click menus', () => {
  it('never shows the browser menu, and gives text fields Cut, Copy, Paste and Select all', async () => {
    const remove = installContextMenus();
    document.body.innerHTML = '<p id="plain">Hello</p><input id="field" />';
    const plain = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    document.getElementById('plain')!.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(true);
    const field = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    document.getElementById('field')!.dispatchEvent(field);
    expect(field.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(popups).toEqual([['Cut', 'Copy', 'Paste', 'Separator', 'Select all']]));
    remove();
  });

  it('skips conditional entries and greys out unavailable ones', async () => {
    const open = vi.fn();
    await showMenu([{ label: 'Open', action: open }, false, 'separator', { label: 'Send files', action: () => {}, enabled: false }, undefined]);
    expect(popups).toEqual([['Open', 'Separator', '(Send files)']]);
    await showMenu([false, 'separator']);
    expect(popups).toHaveLength(1);
  });
});
