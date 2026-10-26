import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Snapshot } from './model';
import App from './App';
import * as service from './service';

vi.mock('./service', () => ({ nativeAvailable: true, subscribe: vi.fn(), snapshot: vi.fn(), perform: vi.fn(), selectFiles: vi.fn(), batchSnapshot: vi.fn(), cancelBatch: vi.fn(), readClipboard: vi.fn(), writeClipboard: vi.fn(), connectionAddresses: vi.fn(), createPairingCode: vi.fn(), revokePairingCode: vi.fn() }));
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
const data: Snapshot = {
  localDevice: { id: 'computer', name: 'My computer', platform: 'windows', port: 53317 },
  peers: [], pairingRequests: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect',
  transfers: [{ id: 'delivered', peerId: 'phone', fileName: 'holiday.jpg', totalBytes: 2048, transferredBytes: 2048, direction: 'send', status: 'complete' }, { id: 'failed', peerId: 'phone', fileName: 'notes.txt', totalBytes: 1024, transferredBytes: 10, direction: 'send', status: 'failed' }],
};
beforeEach(() => {
  vi.mocked(service.subscribe).mockImplementation((onFrame) => { void service.snapshot().then((response) => { if (response?.snapshot) onFrame({ type: 'snapshot', revision: 1, snapshot: response.snapshot }); }); return () => {}; }); vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: data }); vi.mocked(service.batchSnapshot).mockResolvedValue({ revision: 0, picking: false, batch: null }); vi.mocked(service.readClipboard).mockResolvedValue('Only after I ask'); vi.mocked(service.connectionAddresses).mockResolvedValue(['192.168.1.10']); localStorage.clear(); });
afterEach(() => { cleanup(); vi.clearAllMocks(); });

describe('real daemon state in the desktop interface', () => {
  it('shows delivered and failed files in Activity, without vanity totals', async () => {
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() => expect(screen.getByText('My computer')).toBeVisible());
    await user.click(screen.getByRole('button', { name: 'Activity' }));
    expect(screen.getByText('Delivered')).toBeVisible();
    expect(screen.getByText('Couldn’t send')).toBeVisible();
    expect(screen.queryByText('Files delivered')).not.toBeInTheDocument();
  });
  it('reads the clipboard only when Send clipboard is chosen, and sends it in one click', async () => {
    const user = userEvent.setup();
    const phone = { id: 'phone', name: 'Pixel 9', platform: 'android', deviceType: 'phone' as const, address: '192.168.1.2:45454', paired: true, online: true, lastSeen: 0, permissions: { receiveFiles: true, receiveText: true } };
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: { ...data, peers: [phone] } });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2, snapshot: { ...data, peers: [phone] } });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Pixel 9, Android phone, Connected' }));
    expect(service.readClipboard).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Send clipboard' }));
    expect(service.readClipboard).toHaveBeenCalledTimes(1);
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'Only after I ask', kind: 'clipboard' });
    expect(await screen.findByText('Clipboard sent to Pixel 9.')).toBeVisible();
  });
  it('replaces slogans and the hero with a plain empty state', async () => {
    render(<App />);
    expect(await screen.findByText('No devices yet')).toBeVisible();
    expect(screen.queryByText(/Connect your/)).not.toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Add device' }).length).toBeGreaterThan(0);
  });
  it('edits the name in place with the current value filled in', async () => {
    const user = userEvent.setup();
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2, snapshot: { ...data, localDevice: { ...data.localDevice, name: 'Studio PC' } } });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    const field = screen.getByRole('textbox', { name: 'Name' });
    expect(field).toHaveValue('My computer');
    await user.clear(field);
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.type(field, '  Studio PC {Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'rename_local', name: 'Studio PC' });
    await waitFor(() => expect(field).toHaveValue('Studio PC'));
  });
  it('matches the system theme until a theme is chosen', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('radio', { name: 'Match system' })).toBeChecked();
    await user.click(screen.getByRole('radio', { name: 'Light' }));
    expect(document.documentElement.dataset.theme).toBe('light');
  });
});
