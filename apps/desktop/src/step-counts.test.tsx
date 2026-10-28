import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Peer, Snapshot } from './model';
import App from './App';
import * as service from './service';
import type { DropEvent } from './service';
import type { ServiceFrame } from './store';

// Plan §3.2 and §15: clicks or key presses after the app is open, for each
// task, through the real screens. The system picker counts as one step and is
// not clicked here; pasting is "+ paste". Observed counts with people are
// still part of the usability round.
vi.mock('./service', async () => (await import('./test-service')).serviceMock());
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
const now = Math.floor(Date.now() / 1000);
const phone: Peer = { id: 'phone', name: 'Pixel 9', platform: 'android', deviceType: 'phone', address: '192.168.1.2:45454', paired: true, online: true, lastSeen: now, permissions: { receiveFiles: true, receiveText: true }, grantsFromPeer: ['files', 'text'] };
const laptop: Peer = { ...phone, id: 'laptop', name: 'Work laptop', platform: 'windows', deviceType: 'laptop', address: '192.168.1.3:45454' };
const base: Snapshot = {
  localDevice: { id: 'computer', name: 'Studio', platform: 'windows', port: 45454 },
  peers: [phone, laptop], pairingRequests: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect', transfers: [],
};
let push: (frame: ServiceFrame) => void;
function start(snapshot: Snapshot) {
  vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot });
  vi.mocked(service.subscribe).mockImplementation((onFrame) => { push = onFrame; onFrame({ type: 'snapshot', revision: 1, snapshot }); return () => {}; });
}
beforeEach(() => {
  start(base);
  vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
  vi.mocked(service.batchSnapshot).mockResolvedValue({ revision: 0, picking: false, batch: null });
  vi.mocked(service.selectFiles).mockResolvedValue({ revision: 1, picking: false, batch: null });
  vi.mocked(service.readClipboard).mockResolvedValue('From the clipboard');
  vi.mocked(service.connectionAddresses).mockResolvedValue(['192.168.1.10']);
  vi.mocked(service.hostSettings).mockResolvedValue({ autostart: true, notifications: true, globalShortcut: false });
  vi.mocked(service.networkReport).mockResolvedValue({ networkProfile: 'private', firewallRule: true, tailscale: false });
  vi.mocked(service.createPairingCode).mockResolvedValue({ id: 'c'.repeat(32), modules: Array.from({ length: 21 }, () => '1'.repeat(21)), expiresInSeconds: 120 });
  vi.mocked(service.revokePairingCode).mockResolvedValue(undefined);
  vi.mocked(service.publishLibraryFiles).mockResolvedValue({ ok: true, revision: 2 });
  vi.mocked(service.onDrop).mockReturnValue(() => {});
  vi.mocked(service.onNavigate).mockReturnValue(() => {});
  localStorage.clear();
});
afterEach(() => { cleanup(); vi.clearAllMocks(); });

/** userEvent that counts each click and key press the person makes. */
function counted() {
  const user = userEvent.setup();
  let steps = 0;
  return {
    get steps() { return steps; },
    click: async (element: Element) => { steps += 1; await user.click(element); },
    enter: async () => { steps += 1; await user.keyboard('{Enter}'); },
    paste: (text: string) => user.paste(text),
  };
}

describe('steps per task (plan §3.2)', () => {
  it('send clipboard to a device: 1, from its row', async () => {
    const person = counted();
    render(<App />);
    await person.click(await screen.findByRole('button', { name: 'Send clipboard to Pixel 9' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'From the clipboard', kind: 'clipboard' });
    expect(person.steps).toBeLessThanOrEqual(1);
  });
  it('send files: 1 + picker from a row, 0 by dropping on an open device', async () => {
    const person = counted();
    render(<App />);
    await person.click(await screen.findByRole('button', { name: 'Send files to Pixel 9' }));
    expect(service.selectFiles).toHaveBeenCalledWith('phone');
    expect(person.steps).toBeLessThanOrEqual(1);
    cleanup();

    let dropped!: (event: DropEvent) => void;
    vi.mocked(service.onDrop).mockImplementation((handler) => { dropped = handler; return () => {}; });
    vi.mocked(service.sendDropped).mockResolvedValue({ revision: 1, picking: false, batch: null });
    start({ ...base, peers: [phone] });
    render(<App />);
    await screen.findByRole('heading', { level: 1, name: 'Pixel 9' });
    await act(async () => { dropped({ type: 'drop', id: 'drop-1', count: 1 }); });
    expect(service.sendDropped).toHaveBeenCalledWith('drop-1', 'phone');
  });
  it('send a link: paste into the composer, Enter: 1–2 + paste', async () => {
    const person = counted();
    start({ ...base, peers: [phone] });
    render(<App />);
    await person.click(await screen.findByRole('textbox', { name: 'Message or link for Pixel 9' }));
    await person.paste('https://example.com/recipe');
    await person.enter();
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'https://example.com/recipe', kind: 'link' });
    expect(person.steps).toBeLessThanOrEqual(2);
  });
  it('open a received file: 1, in the device’s Activity', async () => {
    const person = counted();
    vi.mocked(service.openReceived).mockResolvedValue(undefined);
    start({ ...base, peers: [phone], transfers: [{ id: 'got', peerId: 'phone', fileName: 'scan.pdf', totalBytes: 10, transferredBytes: 10, direction: 'receive', status: 'complete', startedAt: now }] });
    render(<App />);
    await person.click(await screen.findByRole('button', { name: 'Open scan.pdf' }));
    expect(service.openReceived).toHaveBeenCalledWith('got', false);
    expect(person.steps).toBeLessThanOrEqual(1);
  });
  it('pair a phone that scans the code: 2 on the PC', async () => {
    const person = counted();
    render(<App />);
    await person.click((await screen.findAllByRole('button', { name: 'Add device' }))[0]);
    await screen.findByRole('img', { name: 'OneConnect pairing QR code' });
    // The phone scans the code: the engine reports the request it made.
    const tablet: Peer = { ...phone, id: 'tablet', name: 'Galaxy Tab', deviceType: 'tablet', paired: false };
    await act(async () => {
      push({ type: 'snapshot', revision: 2, snapshot: { ...base, peers: [phone, laptop, tablet], pairingRequests: [{ id: 'scan', peerId: 'tablet', peerName: 'Galaxy Tab', verificationCode: '1', approvedLocally: false, fromCode: true }], invitationMatch: { invitationId: 'c'.repeat(32), peerId: 'tablet', sessionId: 'scan', active: true } } });
    });
    const dialog = await screen.findByRole('dialog', { name: 'Add Galaxy Tab (Android tablet)?' });
    await person.click(within(dialog).getByRole('button', { name: 'Add' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'approve_pairing', requestId: 'scan' });
    expect(person.steps).toBeLessThanOrEqual(2);
  });
  it('let the phone browse PC files: 3 + picker, from its settings', async () => {
    const person = counted();
    start({ ...base, peers: [phone] });
    render(<App />);
    await person.click(await screen.findByRole('button', { name: 'Pixel 9 settings' }));
    await person.click(await screen.findByRole('switch', { name: 'Browse your shared files' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'set_permission', peerId: 'phone', permission: 'library', value: 'allow' });
    await act(async () => { push({ type: 'snapshot', revision: 3, snapshot: { ...base, peers: [{ ...phone, permissions: { ...phone.permissions, shareLibrary: true } }] } }); });
    await person.click(await screen.findByRole('button', { name: 'Add files' }));
    expect(service.publishLibraryFiles).toHaveBeenCalledWith(false);
    expect(person.steps).toBeLessThanOrEqual(3);
  });
});
