import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import PairingDialog from './PairingDialog';
import DeviceDetail from './DeviceDetail';
import { canSend, isActive, isComplete, isOutgoing, progressOf, shareableText } from './model';
import type { PairingRequest, Peer, ServiceResponse, Snapshot, Transfer } from './model';

const peer: Peer = { id: 'phone-1', name: 'My phone', platform: 'android', address: '192.168.1.2:53317', paired: true, online: true, lastSeen: 0, permissions: { receiveFiles: true, receiveText: true } };
const request: PairingRequest = { id: 'request-1', peerId: peer.id, peerName: peer.name, verificationCode: '123456', approvedLocally: false };
function snapshot(pairingRequest = request): Snapshot {
  return { localDevice: { id: 'this-device', name: 'My computer', platform: 'windows', port: 53317 }, peers: [peer], pairingRequests: [pairingRequest], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect' };
}
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
afterEach(cleanup);

describe('verified pairing', () => {
  it('shows discovered devices before a TLS session is connected', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [], peers: [{ ...peer, paired: false, online: false }] }} available busy={false} error="" run={run} onClose={vi.fn()} />);
    await user.click(screen.getByRole('button', { name: /Connect to My phone/ }));
    expect(run).toHaveBeenCalledWith({ action: 'connect', address: peer.address });
  });
  it('requires checking the displayed code before sending approval', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    render(<PairingDialog data={snapshot()} initialRequestId={request.id} available busy={false} error="" run={run} onClose={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Pair devices' })).toBeDisabled();
    await user.click(screen.getByRole('checkbox', { name: 'I checked. The codes match.' }));
    await user.click(screen.getByRole('button', { name: 'Pair devices' }));
    expect(run).toHaveBeenCalledWith({ action: 'approve_pairing', requestId: request.id });
  });
  it('never substitutes a different request when the selected request ends', async () => {
    const user = userEvent.setup();
    const props = { available: true, busy: false, error: '', initialRequestId: request.id, run: vi.fn(), onClose: vi.fn() };
    const { rerender } = render(<PairingDialog data={snapshot()} {...props} />);
    await user.click(screen.getByRole('checkbox'));
    expect(screen.getByRole('button', { name: 'Pair devices' })).toBeEnabled();
    rerender(<PairingDialog data={snapshot({ ...request, id: 'request-2', verificationCode: '654321' })} {...props} />);
    expect(screen.getByText('This connection ended.')).toBeVisible();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(screen.queryByText('654321')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Try another connection' }));
    await user.click(screen.getByRole('button', { name: 'Review request from My phone' }));
    expect(screen.getByRole('checkbox')).not.toBeChecked();
    expect(screen.getByRole('button', { name: 'Pair devices' })).toBeDisabled();
  });
  it('shows local approval as pending, and never claims pairing is complete', () => {
    render(<PairingDialog data={snapshot({ ...request, approvedLocally: true })} initialRequestId={request.id} available busy={false} error="" run={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByText('Waiting for the other device to approve')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Approved here' })).toBeDisabled();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
  });
  it('blocks approving if the service disconnects after checking', async () => {
    const user = userEvent.setup();
    const props = { data: snapshot(), initialRequestId: request.id, busy: false, error: '', run: vi.fn(), onClose: vi.fn() };
    const { rerender } = render(<PairingDialog {...props} available />);
    await user.click(screen.getByRole('checkbox'));
    rerender(<PairingDialog {...props} available={false} />);
    expect(screen.getByRole('button', { name: 'Pair devices' })).toBeDisabled();
  });

  it('uses only the outgoing receipt while an unrelated incoming request arrives', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const initial = { ...snapshot(), peers: [{ ...peer, paired: false }], pairingRequests: [] };
    const incoming = { ...request, id: 'incoming-other', peerId: 'other-phone', peerName: 'Other phone', verificationCode: '999999' };
    const props = { available: true, busy: false, error: '', run, onClose: vi.fn() };
    const view = render(<PairingDialog data={initial} {...props} />);
    await user.click(screen.getByRole('button', { name: /Connect to My phone/ }));
    view.rerender(<PairingDialog data={{ ...initial, pairingRequests: [incoming, request] }} {...props} />);
    expect(screen.getByText('Connecting to your device…')).toBeVisible();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    await act(async () => { finish({ ok: true, connection: { peerId: peer.id, sessionId: 'session-1', pairingRequestId: request.id, paired: false } }); });
    expect(screen.getByLabelText(`Verification code ${request.verificationCode}`)).toBeVisible();
    expect(screen.queryByText(incoming.verificationCode)).not.toBeInTheDocument();
    view.rerender(<PairingDialog data={{ ...initial, peers: [peer], pairingRequests: [incoming, request] }} {...props} />);
    expect(screen.getByRole('checkbox')).not.toBeChecked();
    expect(props.onClose).not.toHaveBeenCalled();
    await user.click(screen.getByRole('checkbox'));
    run.mockResolvedValue({ ok: true });
    await user.click(screen.getByRole('button', { name: 'Pair devices' }));
    expect(run).toHaveBeenLastCalledWith({ action: 'approve_pairing', requestId: request.id });
  });

  it('does not guess a request when the native response lacks a connection receipt', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true, snapshot: snapshot() });
    render(<PairingDialog data={{ ...snapshot(), peers: [{ ...peer, paired: false }] }} available busy={false} error="" run={run} onClose={vi.fn()} />);
    await user.click(screen.getByRole('button', { name: /Connect to My phone/ }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Couldn’t confirm which device connected.');
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
  });

  it('ignores a late paired receipt after the dialog closes', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const close = vi.fn();
    const view = render(<PairingDialog data={{ ...snapshot(), peers: [{ ...peer, paired: false }], pairingRequests: [] }} available busy={false} error="" run={run} onClose={close} />);
    await user.click(screen.getByRole('button', { name: /Connect to My phone/ }));
    view.unmount();
    await act(async () => { finish({ ok: true, connection: { peerId: peer.id, sessionId: 'session-1', pairingRequestId: null, paired: true } }); });
    expect(close).not.toHaveBeenCalled();
  });

  it('reports unavailable discovery from actual service state', () => {
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [], discoveryRunning: false }} available busy={false} error="" run={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByText('Discovery unavailable')).toBeVisible();
    expect(screen.queryByText('Looking nearby')).not.toBeInTheDocument();
  });

  it('does not let an old rejection reply close a newly opened dialog', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const close = vi.fn();
    const old = render(<PairingDialog data={snapshot()} initialRequestId={request.id} available busy={false} error="" run={run} onClose={close} />);
    await user.click(screen.getByRole('button', { name: 'Reject' }));
    old.unmount();
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [] }} available busy={false} error="" run={run} onClose={close} />);
    await act(async () => { finish({ ok: true }); });
    expect(close).not.toHaveBeenCalled();
    expect(screen.getByRole('textbox', { name: 'Connect by address' })).toBeVisible();
  });

  it('finishes an already paired connection without showing an unrelated code', async () => {
    const user = userEvent.setup();
    const close = vi.fn();
    const run = vi.fn().mockResolvedValue({ ok: true, connection: { peerId: peer.id, sessionId: 'trusted-session', pairingRequestId: null, paired: true } });
    render(<PairingDialog data={snapshot()} available busy={false} error="" run={run} onClose={close} />);
    await user.type(screen.getByRole('textbox', { name: 'Connect by address' }), peer.address);
    await user.click(screen.getByRole('button', { name: 'Connect to address' }));
    expect(close).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
  });

  it('ignores the outstanding connection receipt when the service becomes unavailable', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const props = { data: { ...snapshot(), peers: [{ ...peer, paired: false }], pairingRequests: [] }, busy: false, error: '', run, onClose: vi.fn() };
    const view = render(<PairingDialog {...props} available />);
    await user.click(screen.getByRole('button', { name: /Connect to My phone/ }));
    view.rerender(<PairingDialog {...props} available={false} />);
    await act(async () => { finish({ ok: true, connection: { peerId: peer.id, sessionId: 'session-1', pairingRequestId: request.id, paired: false } }); });
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Connect to address' })).toBeDisabled();
    expect(props.onClose).not.toHaveBeenCalled();
  });
});
describe('send permissions and connection changes', () => {
  it.each([
    { label: 'Files and photos', permission: 'files' as const, field: 'receiveFiles' as const },
    { label: 'Text and links', permission: 'text' as const, field: 'receiveText' as const },
  ])('changes only the selected incoming $permission grant for an offline paired peer and follows confirmed state', async ({ label, permission, field }) => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    const offlinePeer = { ...peer, online: false };
    const props = { available: true, busy: false, error: '', run, onClose: vi.fn(), onClipboard: vi.fn() };
    const { rerender } = render(<DeviceDetail peer={offlinePeer} {...props} />);
    const control = screen.getByRole('switch', { name: label });
    expect(control).toBeEnabled();
    expect(control).toBeChecked();
    expect(screen.getByRole('button', { name: 'Send files' })).toBeDisabled();
    await user.click(control);
    expect(run).toHaveBeenCalledWith({ action: 'set_permission', peerId: peer.id, permission, value: 'block' });
    // A successful request alone doesn't manufacture a new permission state.
    expect(control).toBeChecked();
    rerender(<DeviceDetail peer={{ ...offlinePeer, permissions: { ...peer.permissions, [field]: false } }} {...props} />);
    expect(screen.getByRole('switch', { name: label })).not.toBeChecked();
    await user.click(screen.getByRole('switch', { name: label }));
    expect(run).toHaveBeenLastCalledWith({ action: 'set_permission', peerId: peer.id, permission, value: 'allow' });
  });
  it('keeps the confirmed grant after a failed save and blocks changes while busy or the service is unavailable', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue(undefined);
    const props = { peer, available: true, busy: false, error: '', run, onClose: vi.fn(), onClipboard: vi.fn() };
    const { rerender } = render(<DeviceDetail {...props} />);
    await user.click(screen.getByRole('switch', { name: 'Files and photos' }));
    expect(screen.getByRole('switch', { name: 'Files and photos' })).toBeChecked();
    rerender(<DeviceDetail {...props} busy />);
    expect(screen.getByRole('switch', { name: 'Files and photos' })).toBeDisabled();
    rerender(<DeviceDetail {...props} available={false} />);
    expect(screen.getByRole('switch', { name: 'Text and links' })).toBeDisabled();
    expect(run).toHaveBeenCalledTimes(1);
  });
  it('keeps outgoing sends available when both incoming grants are blocked', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    render(<DeviceDetail peer={{ ...peer, permissions: { receiveFiles: false, receiveText: false } }} available busy={false} error="" run={run} onClose={vi.fn()} onClipboard={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Send files' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Send clipboard' })).toBeEnabled();
    await user.type(screen.getByRole('textbox'), 'Still sending');
    await user.click(screen.getByRole('button', { name: 'Send text' }));
    expect(run).toHaveBeenCalledWith({ action: 'send_text', peerId: peer.id, text: 'Still sending', kind: 'text' });
  });
  it('checks the UTF-8 byte limit for multibyte clipboard and text shares', () => {
    expect(shareableText(' ')).toBe(false);
    expect(shareableText('a'.repeat(32_768))).toBe(true);
    expect(shareableText('a'.repeat(32_769))).toBe(false);
    expect(shareableText('😊'.repeat(8192))).toBe(true);
    expect(shareableText('😊'.repeat(8193))).toBe(false);
  });
  it('sends links using the protocol’s link message kind', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    render(<DeviceDetail peer={peer} available busy={false} error="" run={run} onClose={vi.fn()} onClipboard={vi.fn()} />);
    await user.click(screen.getByRole('button', { name: 'Link' }));
    await user.type(screen.getByRole('textbox'), 'https://example.com/notes');
    await user.click(screen.getByRole('button', { name: 'Send link' }));
    expect(run).toHaveBeenCalledWith({ action: 'send_text', peerId: peer.id, text: 'https://example.com/notes', kind: 'link' });
  });
  it('requires a verified, online peer and a running service', () => {
    expect(canSend(true, peer)).toBe(true);
    expect(canSend(true, { ...peer, paired: false })).toBe(false);
    expect(canSend(true, { ...peer, online: false })).toBe(false);
    expect(canSend(false, peer)).toBe(false);
    expect(canSend(true)).toBe(false);
  });
  it('disables native file, clipboard and text actions when an online peer drops offline', () => {
    const props = { available: true, busy: false, error: '', run: vi.fn(), onClose: vi.fn(), onClipboard: vi.fn() };
    const { rerender } = render(<DeviceDetail peer={peer} {...props} />);
    expect(screen.getByRole('button', { name: 'Send files' })).toBeEnabled();
    rerender(<DeviceDetail peer={{ ...peer, online: false }} {...props} />);
    expect(screen.getByRole('button', { name: 'Send files' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Send clipboard' })).toBeDisabled();
    expect(screen.getByRole('textbox')).toBeDisabled();
  });
  it('maps daemon transfer states and clamps progress at boundaries', () => {
    const transfer: Transfer = { id: 'file-1', peerId: peer.id, fileName: 'photo.jpg', direction: 'send', status: 'hashing', totalBytes: 1024, transferredBytes: 0 };
    expect(isActive(transfer)).toBe(true);
    expect(isOutgoing(transfer)).toBe(true);
    expect(isComplete({ ...transfer, status: 'complete' })).toBe(true);
    expect(progressOf({ ...transfer, status: 'complete' })).toBe(100);
    expect(progressOf({ ...transfer, transferredBytes: 2048 })).toBe(100);
    expect(progressOf({ ...transfer, totalBytes: 0 })).toBe(0);
  });
});
