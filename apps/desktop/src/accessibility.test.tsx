import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import axe from 'axe-core';
import type { Peer, Snapshot } from './model';
import App from './App';
import * as service from './service';

// Automated WCAG 2.2 AA checks for each main screen (plan §15 gate). jsdom has
// no layout, so contrast and target size are left to the token checks and the
// manual screen-reader and keyboard passes.
vi.mock('./service', async () => (await import('./test-service')).serviceMock());
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
const now = Math.floor(Date.now() / 1000);
const phone: Peer = { id: 'phone', name: 'Pixel 9', platform: 'android', deviceType: 'phone', address: '192.168.1.2:45454', paired: true, online: true, lastSeen: now, permissions: { receiveFiles: true, receiveText: true }, battery: { level: 78, charging: true, updatedAt: now }, grantsFromPeer: ['files', 'text', 'battery'] };
const nearby: Peer = { id: 'tablet', name: 'Galaxy Tab', platform: 'android', deviceType: 'tablet', address: '192.168.1.3:45454', paired: false, online: true, lastSeen: now, permissions: { receiveFiles: true, receiveText: true } };
const data: Snapshot = {
  localDevice: { id: 'computer', name: 'Studio', platform: 'windows', port: 45454 },
  peers: [phone, nearby], pairingRequests: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect',
  messages: [{ id: 'm1', peerId: 'phone', text: 'https://example.com/recipe', kind: 'link', receivedAt: now, direction: 'receive' }],
  transfers: [{ id: 'delivered', peerId: 'phone', fileName: 'holiday.jpg', totalBytes: 2048, transferredBytes: 2048, direction: 'send', status: 'complete' }],
  groups: [{ id: 'g1', name: 'My devices', members: ['phone'] }],
};
beforeEach(() => {
  vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: data });
  vi.mocked(service.subscribe).mockImplementation((onFrame) => { onFrame({ type: 'snapshot', revision: 1, snapshot: data }); return () => {}; });
  vi.mocked(service.batchSnapshot).mockResolvedValue({ revision: 0, picking: false, batch: null });
  vi.mocked(service.connectionAddresses).mockResolvedValue(['192.168.1.10']);
  vi.mocked(service.hostSettings).mockResolvedValue({ autostart: true, notifications: true, globalShortcut: false });
  vi.mocked(service.networkReport).mockResolvedValue({ networkProfile: 'private', firewallRule: true, tailscale: false });
  vi.mocked(service.createPairingCode).mockResolvedValue({ id: 'c'.repeat(32), modules: Array.from({ length: 21 }, () => '1'.repeat(21)), expiresInSeconds: 120 });
  vi.mocked(service.revokePairingCode).mockResolvedValue(undefined);
  vi.mocked(service.onDrop).mockReturnValue(() => {});
  vi.mocked(service.onNavigate).mockReturnValue(() => {});
  localStorage.clear();
});
afterEach(() => { cleanup(); vi.clearAllMocks(); });

async function violations(): Promise<string[]> {
  const result = await axe.run(document.body, {
    runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
    rules: { 'color-contrast': { enabled: false }, 'target-size': { enabled: false } },
  });
  return result.violations.map((violation) => `${violation.id}: ${violation.nodes.map((node) => node.target.join(' ')).join(', ')}`);
}

describe('WCAG 2.2 AA automated checks', () => {
  it('reports a known problem, so a clean result means something', async () => {
    render(<button />);
    expect((await violations()).some((violation) => violation.startsWith('button-name'))).toBe(true);
  });
  it('Devices, with a connected and a nearby device', async () => {
    render(<App />);
    await screen.findAllByText('Pixel 9');
    expect(await violations()).toEqual([]);
  });
  it('a device page with its Activity and composer', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click((await screen.findAllByRole('button', { name: /Pixel 9/ }))[0]);
    await screen.findByText('holiday.jpg');
    expect(await violations()).toEqual([]);
  });
  it('a group with its devices and composer', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /^My devices/ }));
    await screen.findByRole('checkbox', { name: 'Pixel 9' });
    expect(await violations()).toEqual([]);
  });
  it('Activity', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Activity' }));
    expect(await violations()).toEqual([]);
  });
  it('Settings', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await screen.findByRole('switch', { name: 'Start OneConnect when I sign in' });
    expect(await violations()).toEqual([]);
  });
  it('Add device', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click((await screen.findAllByRole('button', { name: 'Add device' }))[0]);
    await screen.findByRole('img', { name: 'OneConnect pairing QR code' });
    expect(await violations()).toEqual([]);
  });
});
