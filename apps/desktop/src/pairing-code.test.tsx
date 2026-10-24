import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { act, cleanup, render, renderHook, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { usePairingCode } from './use-pairing-code';
import PairingDialog from './PairingDialog';
import * as service from './service';
import type { PairingCode, Snapshot } from './model';

vi.mock('./service', () => ({ createPairingCode: vi.fn(), revokePairingCode: vi.fn() }));
const code = (id = 'a'.repeat(32)): PairingCode => ({ id, modules: Array.from({ length: 21 }, () => '1'.repeat(21)), expiresInSeconds: 120 });
const create = vi.mocked(service.createPairingCode);
const revoke = vi.mocked(service.revokePairingCode);
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn();
});
beforeEach(() => { create.mockReset().mockResolvedValue(code()); revoke.mockReset().mockResolvedValue(undefined); });
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); });

it('revokes a creation reply that arrives after its owner closes', async () => {
  let finish!: (value: PairingCode) => void;
  create.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  const view = renderHook(() => usePairingCode(true));
  view.unmount();
  await act(async () => { finish(code()); });
  expect(revoke).toHaveBeenCalledExactlyOnceWith(code().id);
});

it('revokes the old code before renewal and only revokes the current code on close', async () => {
  create.mockResolvedValueOnce(code()).mockResolvedValueOnce(code('b'.repeat(32)));
  const view = renderHook(() => usePairingCode(true));
  await act(async () => {});
  await act(async () => { await view.result.current.renew(); });
  expect(revoke).toHaveBeenCalledExactlyOnceWith(code().id);
  expect(view.result.current.code?.id).toBe('b'.repeat(32));
  view.unmount();
  expect(revoke.mock.calls.map(([id]) => id)).toEqual(['a'.repeat(32), 'b'.repeat(32)]);
});

it('removes hidden countdown timers and expires from monotonic elapsed time on return', async () => {
  vi.useFakeTimers();
  let hidden = false;
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => hidden);
  const view = renderHook(() => usePairingCode(true));
  await act(async () => {});
  expect(vi.getTimerCount()).toBe(1);
  act(() => { hidden = true; document.dispatchEvent(new Event('visibilitychange')); });
  expect(vi.getTimerCount()).toBe(0);
  act(() => { vi.advanceTimersByTime(121_000); hidden = false; document.dispatchEvent(new Event('visibilitychange')); });
  expect(view.result.current.remaining).toBe(0);
  expect(vi.getTimerCount()).toBe(0);
});

it('rejects malformed native QR data instead of drawing it', async () => {
  create.mockResolvedValueOnce({ ...code(), modules: ['not a matrix'] });
  const view = renderHook(() => usePairingCode(true));
  await act(async () => {});
  expect(view.result.current.code).toBeUndefined();
  expect(view.result.current.error).toContain('Couldn’t display');
  expect(revoke).toHaveBeenCalledWith(code().id);
});

it('selects only the exact invitation session and retains comparison across snapshot polls', async () => {
  const user = userEvent.setup();
  const props = { available: true, busy: false, error: '', run: vi.fn(), onClose: vi.fn() };
  const base: Snapshot = { localDevice: { id: 'desktop', name: 'Computer', platform: 'windows', port: 45454 }, peers: [], pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '/inbox' };
  const request = { id: 'session', peerId: 'phone', peerName: 'Phone', verificationCode: '12345 67890', approvedLocally: false };
  const view = render(<PairingDialog {...props} data={base} />);
  await user.click(screen.getByRole('button', { name: 'Show a pairing code' }));
  expect(await screen.findByRole('img', { name: 'OneConnect pairing QR code' })).toBeVisible();
  view.rerender(<PairingDialog {...props} data={{ ...base, pairingRequests: [request], invitationMatch: { invitationId: 'b'.repeat(32), sessionId: request.id, peerId: request.peerId, active: true } }} />);
  expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
  const matched = { ...base, pairingRequests: [request], invitationMatch: { invitationId: code().id, sessionId: request.id, peerId: request.peerId, active: true } };
  view.rerender(<PairingDialog {...props} data={matched} />);
  await user.click(screen.getByRole('checkbox'));
  view.rerender(<PairingDialog {...props} data={{ ...matched }} />);
  expect(screen.getByRole('checkbox')).toBeChecked();
  expect(revoke).not.toHaveBeenCalled();
  view.rerender(<PairingDialog {...props} data={{ ...matched, pairingRequests: [], invitationMatch: { ...matched.invitationMatch, active: false } }} />);
  expect(screen.getByText('This connection ended.')).toBeVisible();
  view.unmount();
  expect(revoke).toHaveBeenCalledExactlyOnceWith(code().id);
});
