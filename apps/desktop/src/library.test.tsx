import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import Library from './Library';
import type { Snapshot } from './model';
import { fakeService } from './test-service';

vi.mock('./service', () => ({ publishLibraryFiles: vi.fn(), libraryPreview: vi.fn() }));
afterEach(cleanup);
const data: Snapshot = {
  localDevice: { id: 'local', name: 'Computer', platform: 'windows', port: 45454 },
  peers: [{ id: 'phone', name: 'Phone', platform: 'android', paired: true, online: true, address: '', lastSeen: 0, permissions: { receiveFiles: true, receiveText: true } }],
  pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '',
  libraries: [{ peerId: 'phone', requestId: 'request', items: [{ id: 'photo-id', name: 'photo.png', photo: true, size: 32 }, { id: 'note-id', name: 'note.txt', photo: false, size: 16 }], loading: false }],
};
describe('shared library', () => {
  it('browses the device it belongs to and downloads by opaque ID', async () => {
    const state = fakeService(); const run = state.run; const user = userEvent.setup();
    render(<Library photos peer={data.peers[0]} data={data} available service={state} />);
    expect(run).toHaveBeenCalledWith({ action: 'browse_library', peerId: 'phone', offset: 0 });
    expect(screen.getByText('photo.png')).toBeVisible(); expect(screen.queryByText('note.txt')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Download photo.png' }));
    expect(run).toHaveBeenCalledWith({ action: 'download_shared_file', peerId: 'phone', itemId: 'photo-id' });
  });
  it('turns Download into its progress, then into Open', async () => {
    const state = fakeService(); const user = userEvent.setup();
    vi.mocked(state.run).mockResolvedValue({ ok: true });
    const view = render(<Library photos peer={data.peers[0]} data={data} available service={state} />);
    await user.click(screen.getByRole('button', { name: 'Download photo.png' }));
    expect(await screen.findByRole('button', { name: 'Starting…: photo.png' })).toHaveAttribute('aria-busy', 'true');
    const at = Math.floor(Date.now() / 1000);
    const arriving = (transferredBytes: number, status: string) => ({ ...data, transfers: [{ id: 't1', peerId: 'phone', fileName: 'photo.png', totalBytes: 32, transferredBytes, direction: 'receive' as const, status, startedAt: at }] });
    view.rerender(<Library photos peer={data.peers[0]} data={arriving(8, 'receiving')} available service={state} />);
    const button = screen.getByRole('button', { name: '25%: photo.png' });
    expect(button).toHaveAttribute('aria-busy', 'true');
    expect(button.style.getPropertyValue('--progress')).toBe('25%');
    view.rerender(<Library photos peer={data.peers[0]} data={arriving(32, 'complete')} available service={state} />);
    expect(screen.getByRole('button', { name: 'Open photo.png' })).toBeEnabled();
  });
  it('blocks downloads when file receipt is disabled', async () => {
    const peers = [{ ...data.peers[0], permissions: { receiveFiles: false, receiveText: true } }];
    render(<Library photos peer={peers[0]} data={{ ...data, peers }} available service={fakeService()} />);
    expect(screen.getByRole('button', { name: 'Download photo.png' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Download photo.png' })).toHaveAccessibleDescription('Turn on “Phone can send you files” to download.');
  });
});
