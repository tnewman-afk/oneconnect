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
  it('browses an explicitly chosen device and downloads by opaque ID', async () => {
    const state = fakeService(); const run = state.run; const user = userEvent.setup();
    render(<Library photos data={data} available service={state} />);
    expect(run).not.toHaveBeenCalled();
    await user.selectOptions(screen.getByRole('combobox', { name: 'Show' }), 'phone');
    expect(run).toHaveBeenCalledWith({ action: 'browse_library', peerId: 'phone', offset: 0 });
    expect(screen.getByText('photo.png')).toBeVisible(); expect(screen.queryByText('note.txt')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Download' }));
    expect(run).toHaveBeenCalledWith({ action: 'download_shared_file', peerId: 'phone', itemId: 'photo-id' });
  });
  it('blocks downloads when file receipt is disabled', async () => {
    const user = userEvent.setup(); const peers = [{ ...data.peers[0], permissions: { receiveFiles: false, receiveText: true } }];
    render(<Library photos data={{ ...data, peers }} available service={fakeService()} />);
    await user.selectOptions(screen.getByRole('combobox'), 'phone');
    expect(screen.getByRole('button', { name: 'Download' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Download' })).toHaveAccessibleDescription('Turn on “Phone can send you files” to download.');
  });
});
