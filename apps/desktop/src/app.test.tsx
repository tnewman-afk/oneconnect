import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Snapshot } from './model';
import App from './App';
import * as service from './service';

vi.mock('./service', () => ({ nativeAvailable: true, snapshot: vi.fn(), perform: vi.fn(), selectFiles: vi.fn(), batchSnapshot: vi.fn(), cancelBatch: vi.fn(), readClipboard: vi.fn(), writeClipboard: vi.fn() }));
const data: Snapshot = {
  localDevice: { id: 'computer', name: 'My computer', platform: 'windows', port: 53317 },
  peers: [], pairingRequests: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect',
  transfers: [{ id: 'delivered', peerId: 'phone', fileName: 'holiday.jpg', totalBytes: 2048, transferredBytes: 2048, direction: 'send', status: 'complete' }, { id: 'failed', peerId: 'phone', fileName: 'notes.txt', totalBytes: 1024, transferredBytes: 10, direction: 'send', status: 'failed' }],
};
beforeEach(() => { vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: data }); vi.mocked(service.batchSnapshot).mockResolvedValue({ revision: 0, picking: false, batch: null }); vi.mocked(service.readClipboard).mockResolvedValue('Only after I ask'); });
afterEach(() => { cleanup(); vi.clearAllMocks(); });

describe('real daemon state in the desktop interface', () => {
  it('counts only completed transfers and includes their actual bytes', async () => {
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() => expect(screen.getByText('Ready to connect')).toBeVisible());
    await user.click(screen.getByRole('button', { name: 'Transfers' }));
    expect(screen.getByText('Files delivered').previousElementSibling).toHaveTextContent('1');
    expect(screen.getByText('Moved between devices').previousElementSibling).toHaveTextContent('2.0 KB');
    expect(screen.getByText('Complete')).toBeVisible();
  });
  it('does not read the clipboard at startup or on navigation, and requires a deliberate read', async () => {
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() => expect(screen.getByText('Ready to connect')).toBeVisible());
    expect(service.readClipboard).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Clipboard' }));
    expect(service.readClipboard).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Read clipboard' }));
    expect(service.readClipboard).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('textbox', { name: 'Text to share' })).toHaveValue('Only after I ask');
    expect(screen.getByRole('button', { name: 'Send clipboard' })).toBeDisabled();
    expect(service.perform).not.toHaveBeenCalled();
  });
});
