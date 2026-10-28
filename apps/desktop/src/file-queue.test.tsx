import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, renderHook, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { BatchEnvelope, FileBatch, Snapshot } from './model';
import BatchPanel from './BatchPanel';
import App from './App';
import * as service from './service';
import { useFileQueue } from './use-file-queue';

vi.mock('./service', async () => (await import('./test-service')).serviceMock());
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
const batch: FileBatch = { id: 'native-batch', peerId: 'verified-phone', peerName: 'Phone', status: 'waiting', error: null, items: [{ index: 0, fileName: 'photo.jpg', totalBytes: 10, transferredBytes: 0, status: 'waiting', transferId: null, error: null }] };
function envelope(revision: number, current: FileBatch | null = batch): BatchEnvelope { return { revision, picking: false, batch: current }; }
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>((complete) => { resolve = complete; }); return { promise, resolve }; }
beforeEach(() => {
  vi.mocked(service.subscribe).mockImplementation((onFrame) => { void service.snapshot().then((response) => { if (response?.snapshot) onFrame({ type: 'snapshot', revision: 1, snapshot: response.snapshot }); }); return () => {}; }); vi.mocked(service.batchSnapshot).mockResolvedValue(envelope(0, null)); });
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); vi.resetAllMocks(); });

describe('native file queue receipts', () => {
  it.each(['waiting', 'waiting_device'] as const)('watches a %s batch, then stops after the final receipt', async (status) => {
    vi.useFakeTimers();
    const { result } = renderHook(useFileQueue);
    await act(async () => {});
    expect(service.batchSnapshot).toHaveBeenCalledTimes(1);
    await act(async () => { await vi.advanceTimersByTimeAsync(5_000); });
    expect(service.batchSnapshot).toHaveBeenCalledTimes(1);
    vi.mocked(service.selectFiles).mockResolvedValue(envelope(2, { ...batch, status }));
    vi.mocked(service.batchSnapshot).mockResolvedValue(envelope(2, { ...batch, status }));
    await act(async () => { await result.current.choose('verified-phone'); });
    expect(result.current.busy).toBe(true);
    await act(async () => { await vi.advanceTimersByTimeAsync(1_000); });
    expect(service.batchSnapshot).toHaveBeenCalledTimes(2);
    vi.mocked(service.batchSnapshot).mockResolvedValue(envelope(3, { ...batch, status: 'complete' }));
    await act(async () => { await vi.advanceTimersByTimeAsync(1_000); });
    expect(result.current.batch?.status).toBe('complete');
    const calls = vi.mocked(service.batchSnapshot).mock.calls.length;
    await act(async () => { await vi.advanceTimersByTimeAsync(5_000); });
    expect(service.batchSnapshot).toHaveBeenCalledTimes(calls);
  });

  it('skips hidden batch polls and refreshes the native outcome when the window returns', async () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
    vi.mocked(service.batchSnapshot).mockResolvedValue(envelope(1));
    const { result } = renderHook(useFileQueue);
    await act(async () => {});
    hidden.mockReturnValue(true);
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(vi.getTimerCount()).toBe(0);
    await act(async () => { await vi.advanceTimersByTimeAsync(3_000); });
    expect(service.batchSnapshot).toHaveBeenCalledTimes(1);
    vi.mocked(service.batchSnapshot).mockResolvedValue(envelope(2, { ...batch, status: 'complete' }));
    hidden.mockReturnValue(false);
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(result.current.batch?.status).toBe('complete');
    expect(service.batchSnapshot).toHaveBeenCalledTimes(2);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('rejects a stale poll after cancellation and keeps cancellation available while waiting', async () => {
    const old = deferred<BatchEnvelope>();
    vi.mocked(service.batchSnapshot).mockResolvedValueOnce(envelope(3)).mockReturnValueOnce(old.promise);
    vi.mocked(service.cancelBatch).mockResolvedValue(envelope(5, { ...batch, status: 'cancelled', items: [{ ...batch.items[0], status: 'cancelled' }] }));
    const { result } = renderHook(useFileQueue);
    await waitFor(() => expect(result.current.batch?.status).toBe('waiting'));
    let poll!: Promise<void>;
    act(() => { poll = result.current.refresh(); });
    await act(async () => { await result.current.cancel(); });
    expect(service.cancelBatch).toHaveBeenCalledWith('native-batch');
    expect(result.current.busy).toBe(false);
    await act(async () => { old.resolve(envelope(4)); await poll; });
    expect(result.current.batch?.status).toBe('cancelled');
  });
  it('opens only one chooser and keeps its recipient fixed until the native result returns', async () => {
    const pending = deferred<BatchEnvelope>();
    vi.mocked(service.selectFiles).mockReturnValue(pending.promise);
    const { result } = renderHook(useFileQueue);
    await waitFor(() => expect(service.batchSnapshot).toHaveBeenCalled());
    let selected!: Promise<boolean>;
    act(() => { selected = result.current.choose('verified-phone'); });
    await act(async () => { expect(await result.current.choose('other-phone')).toBe(false); });
    expect(service.selectFiles).toHaveBeenCalledTimes(1);
    expect(service.selectFiles).toHaveBeenCalledWith('verified-phone');
    expect(result.current.selecting).toBe(true);
    await act(async () => { pending.resolve(envelope(2)); expect(await selected).toBe(true); });
    expect(result.current.batch?.peerId).toBe('verified-phone');
    expect(result.current.selecting).toBe(false);
  });
  it('does not claim cancellation until the native receipt settles, and retains completion if it won', async () => {
    const pending = deferred<BatchEnvelope>();
    vi.mocked(service.batchSnapshot).mockResolvedValue(envelope(1));
    vi.mocked(service.cancelBatch).mockReturnValue(pending.promise);
    const { result } = renderHook(useFileQueue);
    await waitFor(() => expect(result.current.batch).not.toBeNull());
    let cancelled!: Promise<void>;
    act(() => { cancelled = result.current.cancel(); });
    expect(result.current.cancelling).toBe(true);
    expect(result.current.batch?.status).toBe('waiting');
    await act(async () => { await result.current.cancel(); });
    expect(service.cancelBatch).toHaveBeenCalledTimes(1);
    await act(async () => { pending.resolve(envelope(3, { ...batch, status: 'complete', items: [{ ...batch.items[0], status: 'complete', transferredBytes: 10 }] })); await cancelled; });
    expect(result.current.batch?.status).toBe('complete');
    expect(result.current.busy).toBe(false);
  });
  it('shows an honest partial receipt and file-specific errors', async () => {
    const user = userEvent.setup();
    render(<BatchPanel batch={{ ...batch, status: 'partial', items: [{ ...batch.items[0], status: 'failed', error: 'This file can’t be read.' }, { ...batch.items[0], index: 1, fileName: 'notes.txt', status: 'complete' }] }} cancelling={false} onCancel={vi.fn()} />);
    expect(screen.getByText('Finished with some files skipped')).toBeVisible();
    expect(screen.queryByText('Every file delivered')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Cancel batch' })).not.toBeInTheDocument();
    await user.click(screen.getByText('See all 2 files'));
    expect(screen.getByText('This file can’t be read.')).toBeVisible();
  });
  it('explains an offline queue and lets the user cancel before reconnecting', async () => {
    const user = userEvent.setup();
    const cancel = vi.fn();
    render(<BatchPanel batch={{ ...batch, status: 'waiting_device' }} cancelling={false} onCancel={cancel} />);
    expect(screen.getByRole('heading', { name: 'Waiting for device' })).toBeVisible();
    expect(screen.getByText('Waiting for Phone to connect')).toBeVisible();
    expect(screen.getByText(/queue is cleared when the app exits/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Cancel batch' }));
    expect(cancel).toHaveBeenCalledTimes(1);
  });
  it('queues files for the chosen device while leaving other actions usable', async () => {
    const user = userEvent.setup();
    const data: Snapshot = { localDevice: { id: 'computer', name: 'Computer', platform: 'windows', port: 45454 }, peers: [{ id: 'verified-phone', name: 'Phone', platform: 'android', deviceType: 'phone', address: '192.168.1.2:45454', paired: true, online: true, lastSeen: 0, permissions: { receiveFiles: true, receiveText: true } }], pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect' };
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: data });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2, snapshot: data });
    vi.mocked(service.selectFiles).mockResolvedValue(envelope(2));
    vi.mocked(service.readClipboard).mockResolvedValue('A note');
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Send files' }));
    expect(service.selectFiles).toHaveBeenCalledWith('verified-phone');
    expect(await screen.findByRole('button', { name: 'Cancel batch' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Send files' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Send clipboard' }));
    expect(service.readClipboard).toHaveBeenCalledTimes(1);
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'verified-phone', text: 'A note', kind: 'clipboard' });
  });
});
