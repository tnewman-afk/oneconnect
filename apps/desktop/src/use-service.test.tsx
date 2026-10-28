import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import type { ServiceResponse, Snapshot } from './model';
import * as service from './service';
import type { ServiceFrame } from './store';
import { applyEvents, ServiceStore } from './store';
import { useService } from './use-service';

vi.mock('./service', () => ({ nativeAvailable: true, snapshot: vi.fn(), perform: vi.fn(), subscribe: vi.fn() }));
let push: (frame: ServiceFrame) => void;
beforeEach(() => {
  vi.mocked(service.subscribe).mockImplementation((onFrame) => { push = onFrame; return vi.fn(); });
});
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); vi.resetAllMocks(); });

function snapshot(receiveFiles: boolean, shareBattery = false): Snapshot {
  return { localDevice: { id: 'computer', name: 'Computer', platform: 'windows', port: 45454 }, peers: [{ id: 'phone', name: 'Phone', platform: 'android', address: '192.168.1.2:45454', paired: true, online: false, lastSeen: 0, permissions: { receiveFiles, receiveText: true, shareBattery } }], pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect' };
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((complete) => { resolve = complete; });
  return { promise, resolve };
}
async function started() {
  const view = renderHook(useService);
  await act(async () => { push({ type: 'snapshot', revision: 1, snapshot: snapshot(true) }); });
  return view;
}

describe('pushed engine state', () => {
  it('shows pushed changes without polling', async () => {
    vi.useFakeTimers();
    const { result } = await started();
    expect(result.current.available).toBe(true);
    await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
    expect(service.snapshot).not.toHaveBeenCalled();
    expect(service.perform).not.toHaveBeenCalled();
    const renamed = { ...snapshot(true).peers[0], name: 'Pixel 9' };
    await act(async () => { push({ type: 'events', base: 1, revision: 2, events: [{ type: 'peer', peer: renamed }] }); });
    expect(result.current.data?.peers[0].name).toBe('Pixel 9');
    expect(result.current.revision).toBe(2);
  });
  it('ignores stale frames and fetches a snapshot when events skip a revision', async () => {
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, revision: 9, snapshot: snapshot(false) });
    const { result } = await started();
    await act(async () => { push({ type: 'events', base: 0, revision: 1, events: [{ type: 'peerRemoved', id: 'phone' }] }); });
    expect(result.current.data?.peers).toHaveLength(1);
    await act(async () => { push({ type: 'events', base: 5, revision: 6, events: [] }); });
    await waitFor(() => expect(result.current.revision).toBe(9));
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
  });
  it('does not let an older response undo a newer pushed state', async () => {
    const { result } = await started();
    await act(async () => { push({ type: 'snapshot', revision: 5, snapshot: snapshot(false) }); });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 3, snapshot: snapshot(true) });
    await act(async () => { await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'files', value: 'allow' }); });
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 6, snapshot: snapshot(true) });
    await act(async () => { await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'files', value: 'allow' }); });
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(true);
  });
  it('runs other controls while one change is pending, ignoring only a repeat of the same control', async () => {
    const pending = deferred<ServiceResponse>();
    vi.mocked(service.perform).mockReturnValueOnce(pending.promise).mockResolvedValue({ ok: true, revision: 2, snapshot: snapshot(true) });
    const { result } = await started();
    const files = { action: 'set_permission', peerId: 'phone', permission: 'files', value: 'block' } as const;
    let change!: Promise<ServiceResponse | undefined>;
    act(() => { change = result.current.run(files); });
    expect(result.current.pending('permission:phone:files')).toBe(true);
    expect(result.current.pending('permission:phone:text')).toBe(false);
    let repeat: ServiceResponse | undefined;
    await act(async () => {
      repeat = await result.current.run(files);
      await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'text', value: 'block' });
    });
    expect(repeat).toBeUndefined();
    expect(service.perform).toHaveBeenCalledTimes(2);
    await act(async () => { pending.resolve({ ok: true, revision: 3, snapshot: snapshot(false) }); await change; });
    expect(result.current.busy).toBe(false);
    expect(result.current.data?.peers[0].permissions.receiveFiles).toBe(false);
  });
  it('keeps battery consent unchanged and reports a rejected save next to its control', async () => {
    vi.mocked(service.perform).mockResolvedValue({ ok: false, error: 'Could not save sharing settings.' });
    const { result } = await started();
    await act(async () => { await result.current.run({ action: 'set_permission', peerId: 'phone', permission: 'battery', value: 'allow' }); });
    expect(result.current.data?.peers[0].permissions.shareBattery).toBe(false);
    expect(result.current.errorFor('permission:phone:battery')).toBe('Could not save sharing settings.');
    expect(result.current.errorFor('permission:phone:files')).toBe('');
    expect(result.current.connectionError).toBe('');
  });
  it('reports an outage, then recovers from the next snapshot', async () => {
    const { result } = await started();
    await act(async () => { push({ type: 'unavailable', error: 'The connection service stopped.' }); });
    expect(result.current.available).toBe(false);
    expect(result.current.connectionError).toBe('The connection service stopped.');
    await act(async () => { push({ type: 'snapshot', revision: 1, snapshot: snapshot(true) }); });
    expect(result.current.available).toBe(true);
  });
  it('checks the revision cheaply on focus and refetches only when it differs', async () => {
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 1 });
    vi.mocked(service.snapshot).mockResolvedValue({ ok: true, revision: 4, snapshot: snapshot(false) });
    const { result } = await started();
    await act(async () => { window.dispatchEvent(new Event('focus')); });
    expect(service.perform).toHaveBeenCalledWith({ action: 'revision' });
    expect(service.snapshot).not.toHaveBeenCalled();
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 4 });
    await act(async () => { window.dispatchEvent(new Event('focus')); });
    await waitFor(() => expect(result.current.revision).toBe(4));
  });
});

describe('event reducer', () => {
  it('applies keyed upserts and removals in order', () => {
    const base = snapshot(true);
    const next = applyEvents(base, [
      { type: 'peer', peer: { ...base.peers[0], online: true } },
      { type: 'message', message: { id: 'm', peerId: 'phone', text: 'hi', kind: 'text', receivedAt: 1 } },
      { type: 'localDevice', device: { ...base.localDevice, name: 'Studio' } },
      { type: 'grantRequest', request: { id: 'g', peerId: 'phone', feature: 'library', requestedAt: 1 } },
      { type: 'grantRequestRemoved', id: 'g' },
      { type: 'peerRemoved', id: 'nobody' },
    ]);
    expect(next.peers[0].online).toBe(true);
    expect(next.messages).toHaveLength(1);
    expect(next.localDevice.name).toBe('Studio');
    expect(next.grantRequests).toEqual([]);
    expect(base.peers[0].online).toBe(false);
  });
  it('resolves a waiter once its revision arrives', async () => {
    const store = new ServiceStore();
    store.accept({ type: 'snapshot', revision: 1, snapshot: snapshot(true) });
    let reached = false;
    void store.reached(2).then(() => { reached = true; });
    await Promise.resolve();
    expect(reached).toBe(false);
    store.accept({ type: 'events', base: 1, revision: 2, events: [] });
    await Promise.resolve();
    expect(reached).toBe(true);
  });
});
