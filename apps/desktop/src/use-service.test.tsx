import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import type { ServiceResponse, Snapshot } from './model';
import * as service from './service';
import { useService } from './use-service';

vi.mock('./service', () => ({ nativeAvailable: true, snapshot: vi.fn(), perform: vi.fn() }));
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); vi.resetAllMocks(); });

function snapshot(receiveFiles: boolean, shareBattery = false): Snapshot {
  return { localDevice: { id: 'computer', name: 'Computer', platform: 'windows', port: 53317 }, peers: [{ id: 'phone', name: 'Phone', platform: 'android', address: '192.168.1.2:53317', paired: true, online: false, lastSeen: 0, permissions: { receiveFiles, receiveText: true, shareBattery } }], pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect' };
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((complete) => { resolve = complete; });
  return { promise, resolve };
}

describe('authoritative sharing permissions', () => {
  it('removes hidden polling timers and refreshes authoritative state on return', async () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: snapshot(true) });
    const { result, unmount } = renderHook(useService);
    await act(async () => {});
    expect(service.snapshot).toHaveBeenCalledTimes(1);
    hidden.mockReturnValue(true);
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(vi.getTimerCount()).toBe(0);
    await act(async () => { await vi.advanceTimersByTimeAsync(8_000); });
    expect(service.snapshot).toHaveBeenCalledTimes(1);
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: snapshot(false) });
    hidden.mockReturnValue(false);
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(service.snapshot).toHaveBeenCalledTimes(2);
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
    expect(vi.getTimerCount()).toBe(1);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
  it('does not let an older poll undo the grant returned by a successful action', async () => {
    const oldPoll = deferred<ServiceResponse>();
    const allowed = { ok: true, snapshot: snapshot(true) };
    const blocked = { ok: true, snapshot: snapshot(false) };
    vi.mocked(service.snapshot).mockResolvedValue(blocked).mockResolvedValueOnce(allowed).mockImplementationOnce(() => oldPoll.promise);
    vi.mocked(service.perform).mockResolvedValue(blocked);
    const { result } = renderHook(useService);
    await waitFor(() => expect(result.current.available).toBe(true));
    let refresh!: Promise<void>;
    act(() => { refresh = result.current.refresh(); });
    expect(service.snapshot).toHaveBeenCalledTimes(2);
    await act(async () => { await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'files', value: 'block' }); });
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
    await act(async () => { oldPoll.resolve(allowed); await refresh; });
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
  });
  it('skips polling and duplicate grant actions while the first change is pending', async () => {
    const pending = deferred<ServiceResponse>();
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: snapshot(true) });
    vi.mocked(service.perform).mockReturnValue(pending.promise);
    const { result } = renderHook(useService);
    await waitFor(() => expect(result.current.available).toBe(true));
    let change!: Promise<ServiceResponse | undefined>;
    act(() => { change = result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'files', value: 'block' }); });
    expect(result.current.busy).toBe(true);
    await act(async () => { await result.current.refresh(); await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'text', value: 'block' }); });
    expect(service.snapshot).toHaveBeenCalledTimes(1);
    expect(service.perform).toHaveBeenCalledTimes(1);
    await act(async () => { pending.resolve({ ok: true, snapshot: snapshot(false) }); await change; });
    expect(result.current.busy).toBe(false);
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
  });
  it('waits for confirmed battery consent and rejects a stale poll after the save', async () => {
    const oldPoll = deferred<ServiceResponse>();
    const pending = deferred<ServiceResponse>();
    const off = { ok: true, snapshot: snapshot(true, false) };
    const on = { ok: true, snapshot: snapshot(true, true) };
    vi.mocked(service.snapshot).mockResolvedValue(on).mockResolvedValueOnce(off).mockReturnValueOnce(oldPoll.promise);
    vi.mocked(service.perform).mockReturnValue(pending.promise);
    const { result } = renderHook(useService);
    await waitFor(() => expect(result.current.available).toBe(true));
    let refresh!: Promise<void>;
    let change!: Promise<ServiceResponse | undefined>;
    act(() => { refresh = result.current.refresh(); });
    act(() => { change = result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'battery', value: 'allow' }); });
    expect(result.current.busy).toBe(true);
    expect(result.current.data?.peers[0].permissions.shareBattery).toBe(false);
    await act(async () => { pending.resolve(on); await change; oldPoll.resolve(off); await refresh; });
    expect(result.current.busy).toBe(false);
    expect(result.current.data?.peers[0].permissions.shareBattery).toBe(true);
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(true);
    expect(result.current.data?.peers[0].permissions.receiveText).toBe(true);
  });
  it('keeps battery consent unchanged and reports a rejected native save', async () => {
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot: snapshot(true, true) });
    vi.mocked(service.perform).mockResolvedValue({ ok: false, error: 'Could not save sharing settings.' });
    const { result } = renderHook(useService);
    await waitFor(() => expect(result.current.available).toBe(true));
    await act(async () => { await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'battery', value: 'block' }); });
    expect(result.current.data?.peers[0].permissions.shareBattery).toBe(true);
    expect(result.current.error).toBe('Could not save sharing settings.');
    expect(result.current.busy).toBe(false);
  });
});
