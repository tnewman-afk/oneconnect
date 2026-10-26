import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import PairingDialog from './PairingDialog';
import DeviceDetail from './DeviceDetail';
import { canSend, deviceStatus, isActive, isComplete, isLink, isOutgoing, nameProblem, progressOf, shareableText } from './model';
import type { PairingRequest, Peer, ServiceResponse, Snapshot, Transfer } from './model';
import * as service from './service';
import { fakeService } from './test-service';

vi.mock('./service', () => ({ createPairingCode: vi.fn(), revokePairingCode: vi.fn() }));
const peer: Peer = { id: 'phone-1', name: 'My phone', platform: 'android', deviceType: 'phone', address: '192.168.1.2:45454', paired: true, online: true, lastSeen: 0, permissions: { receiveFiles: true, receiveText: true } };
const request: PairingRequest = { id: 'request-1', peerId: peer.id, peerName: peer.name, verificationCode: '123456', approvedLocally: false };
function snapshot(pairingRequest = request): Snapshot {
  return { localDevice: { id: 'this-device', name: 'Work PC', platform: 'windows', port: 45454 }, peers: [peer], pairingRequests: [pairingRequest], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect' };
}
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
beforeEach(() => {
  vi.mocked(service.createPairingCode).mockReset().mockResolvedValue({ id: 'c'.repeat(32), modules: Array.from({ length: 21 }, () => '1'.repeat(21)), expiresInSeconds: 120 });
  vi.mocked(service.revokePairingCode).mockReset().mockResolvedValue(undefined);
});
afterEach(cleanup);
const FLOW = 'add-device';

describe('add a device', () => {
  it('lists nearby devices with an Add button that connects in this flow', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [], peers: [{ ...peer, paired: false, online: false }] }} available run={run} onClose={vi.fn()} />);
    expect(await screen.findByRole('img', { name: 'OneConnect pairing QR code' })).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Add My phone, Android phone' }));
    expect(run).toHaveBeenCalledWith({ action: 'connect', address: peer.address }, FLOW);
  });
  it('approves with one Codes match button', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true });
    render(<PairingDialog data={snapshot()} initialRequestId={request.id} available run={run} onClose={vi.fn()} />);
    expect(screen.getByRole('dialog', { name: 'Check the code' })).toBeVisible();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Codes match' }));
    expect(run).toHaveBeenCalledWith({ action: 'approve_pairing', requestId: request.id }, FLOW);
  });
  it('never substitutes a different request when the selected request ends', async () => {
    const user = userEvent.setup();
    const props = { available: true, initialRequestId: request.id, run: vi.fn(), onClose: vi.fn() };
    const { rerender } = render(<PairingDialog data={snapshot()} {...props} />);
    rerender(<PairingDialog data={snapshot({ ...request, id: 'request-2', verificationCode: '654321' })} {...props} />);
    expect(screen.getByText('My phone stopped responding')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Codes match' })).not.toBeInTheDocument();
    expect(screen.queryByText('654321')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    await user.click(screen.getByRole('button', { name: 'Review request from My phone' }));
    expect(screen.getByText('654321')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Codes match' })).toBeEnabled();
  });
  it('shows local approval as pending, and never claims pairing is complete', () => {
    render(<PairingDialog data={snapshot({ ...request, approvedLocally: true })} initialRequestId={request.id} available run={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByText('Waiting for My phone…')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Codes match' })).toBeDisabled();
  });
  it('blocks approving if the service disconnects', () => {
    const props = { data: snapshot(), initialRequestId: request.id, run: vi.fn(), onClose: vi.fn() };
    const { rerender } = render(<PairingDialog {...props} available />);
    rerender(<PairingDialog {...props} available={false} />);
    expect(screen.getByRole('button', { name: 'Codes match' })).toBeDisabled();
  });
  it('uses only the outgoing receipt while an unrelated incoming request arrives', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const initial = { ...snapshot(), peers: [{ ...peer, paired: false }], pairingRequests: [] };
    const incoming = { ...request, id: 'incoming-other', peerId: 'other-phone', peerName: 'Other phone', verificationCode: '999999' };
    const props = { available: true, run, onClose: vi.fn() };
    const view = render(<PairingDialog data={initial} {...props} />);
    await user.click(screen.getByRole('button', { name: /^Add My phone/ }));
    view.rerender(<PairingDialog data={{ ...initial, pairingRequests: [incoming, request] }} {...props} />);
    expect(screen.getByText('Connecting to My phone…')).toBeVisible();
    await act(async () => { finish({ ok: true, connection: { peerId: peer.id, sessionId: 'session-1', pairingRequestId: request.id, paired: false } }); });
    expect(screen.getByLabelText(`Verification code ${request.verificationCode}`)).toBeVisible();
    expect(screen.queryByText(incoming.verificationCode)).not.toBeInTheDocument();
    view.rerender(<PairingDialog data={{ ...initial, peers: [peer], pairingRequests: [incoming, request] }} {...props} />);
    expect(props.onClose).not.toHaveBeenCalled();
    run.mockResolvedValue({ ok: true });
    await user.click(screen.getByRole('button', { name: 'Codes match' }));
    expect(run).toHaveBeenLastCalledWith({ action: 'approve_pairing', requestId: request.id }, FLOW);
  });
  it('does not guess a request when the native response lacks a connection receipt', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue({ ok: true, snapshot: snapshot() });
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [], peers: [{ ...peer, paired: false }] }} available run={run} onClose={vi.fn()} />);
    await user.click(screen.getByRole('button', { name: /^Add My phone/ }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Couldn’t confirm which device connected.');
    expect(screen.queryByRole('button', { name: 'Codes match' })).not.toBeInTheDocument();
  });
  it('ignores a late paired receipt after the dialog closes', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const close = vi.fn();
    const view = render(<PairingDialog data={{ ...snapshot(), peers: [{ ...peer, paired: false }], pairingRequests: [] }} available run={run} onClose={close} />);
    await user.click(screen.getByRole('button', { name: /^Add My phone/ }));
    view.unmount();
    await act(async () => { finish({ ok: true, connection: { peerId: peer.id, sessionId: 'session-1', pairingRequestId: null, paired: true } }); });
    expect(close).not.toHaveBeenCalled();
  });
  it('reports unavailable discovery from actual service state', () => {
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [], discoveryRunning: false }} available run={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByText('Discovery unavailable')).toBeVisible();
    expect(screen.queryByText('Looking…')).not.toBeInTheDocument();
  });
  it('does not let an old rejection reply close a newly opened dialog', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const close = vi.fn();
    const old = render(<PairingDialog data={snapshot()} initialRequestId={request.id} available run={run} onClose={close} />);
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    old.unmount();
    render(<PairingDialog data={{ ...snapshot(), pairingRequests: [] }} available run={run} onClose={close} />);
    await act(async () => { finish({ ok: true }); });
    expect(close).not.toHaveBeenCalled();
    expect(screen.getByRole('dialog', { name: 'Add a device' })).toBeVisible();
  });
  it('finishes an already paired connection by address without showing a code', async () => {
    const user = userEvent.setup();
    const close = vi.fn();
    const run = vi.fn().mockResolvedValue({ ok: true, connection: { peerId: peer.id, sessionId: 'trusted-session', pairingRequestId: null, paired: true } });
    render(<PairingDialog data={snapshot()} available run={run} onClose={close} />);
    await user.click(screen.getByRole('button', { name: 'Other ways' }));
    await user.type(screen.getByRole('textbox', { name: 'Connect by address' }), peer.address);
    await user.click(screen.getByRole('button', { name: 'Connect to address' }));
    expect(close).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: 'Codes match' })).not.toBeInTheDocument();
  });
  it('ignores the outstanding connection receipt when the service becomes unavailable', async () => {
    const user = userEvent.setup();
    let finish!: (response: ServiceResponse) => void;
    const run = vi.fn().mockReturnValue(new Promise<ServiceResponse>((resolve) => { finish = resolve; }));
    const props = { data: { ...snapshot(), peers: [{ ...peer, paired: false }], pairingRequests: [] }, run, onClose: vi.fn() };
    const view = render(<PairingDialog {...props} available />);
    await user.click(screen.getByRole('button', { name: /^Add My phone/ }));
    view.rerender(<PairingDialog {...props} available={false} />);
    await act(async () => { finish({ ok: true, connection: { peerId: peer.id, sessionId: 'session-1', pairingRequestId: request.id, paired: false } }); });
    expect(screen.queryByRole('button', { name: 'Codes match' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Other ways' }));
    expect(screen.getByRole('button', { name: 'Connect to address' })).toBeDisabled();
    expect(props.onClose).not.toHaveBeenCalled();
  });
  it('keeps the code valid while its own pairing request is being checked', async () => {
    const data = snapshot();
    const matched = { ...data, invitationMatch: { invitationId: 'c'.repeat(32), sessionId: request.id, peerId: request.peerId, active: true } };
    const view = render(<PairingDialog data={{ ...data, pairingRequests: [] }} available run={vi.fn()} onClose={vi.fn()} />);
    await screen.findByRole('img', { name: 'OneConnect pairing QR code' });
    view.rerender(<PairingDialog data={matched} available run={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Codes match' })).toBeVisible();
    expect(service.revokePairingCode).not.toHaveBeenCalled();
    view.unmount();
    expect(service.revokePairingCode).toHaveBeenCalledExactlyOnceWith('c'.repeat(32));
  });
});

describe('device permissions and sending', () => {
  it.each([
    { label: 'Send you files', permission: 'files' as const, field: 'receiveFiles' as const },
    { label: 'Send you text and links', permission: 'text' as const, field: 'receiveText' as const },
  ])('changes only the selected $permission grant for an offline paired device and follows confirmed state', async ({ label, permission, field }) => {
    const user = userEvent.setup();
    const state = fakeService();
    const offlinePeer = { ...peer, online: false };
    const props = { available: true, service: state, onClose: vi.fn(), onClipboard: vi.fn() };
    const { rerender } = render(<DeviceDetail peer={offlinePeer} {...props} />);
    expect(screen.getByRole('region', { name: 'My phone can' })).toBeVisible();
    const control = screen.getByRole('switch', { name: label });
    expect(control).toBeEnabled();
    expect(control).toBeChecked();
    expect(screen.getByRole('button', { name: 'Send files' })).toBeDisabled();
    await user.click(control);
    expect(state.run).toHaveBeenCalledWith({ action: 'set_permission', peerId: peer.id, permission, value: 'block' });
    // A successful request alone doesn't manufacture a new permission state.
    expect(control).toBeChecked();
    rerender(<DeviceDetail peer={{ ...offlinePeer, permissions: { ...peer.permissions, [field]: false } }} {...props} />);
    expect(screen.getByRole('switch', { name: label })).not.toBeChecked();
    await user.click(screen.getByRole('switch', { name: label }));
    expect(state.run).toHaveBeenLastCalledWith({ action: 'set_permission', peerId: peer.id, permission, value: 'allow' });
  });
  it('keeps other controls usable and focused while one change is pending', async () => {
    const user = userEvent.setup();
    const state = fakeService(vi.fn().mockResolvedValue({ ok: true }), { pending: [`permission:${peer.id}:files`], errors: { [`permission:${peer.id}:text`]: 'Could not save sharing settings.' } });
    render(<DeviceDetail peer={peer} available service={state} onClose={vi.fn()} onClipboard={vi.fn()} />);
    const files = screen.getByRole('switch', { name: 'Send you files' });
    files.focus();
    await user.click(files);
    expect(state.run).not.toHaveBeenCalled();
    expect(files).toHaveAttribute('aria-busy', 'true');
    expect(files).toHaveFocus();
    expect(files).toBeEnabled();
    await user.click(screen.getByRole('switch', { name: 'See your battery' }));
    expect(state.run).toHaveBeenCalledWith({ action: 'set_permission', peerId: peer.id, permission: 'battery', value: 'allow' });
    // The error stays next to the control that caused it.
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save sharing settings.');
  });
  it('disables changes without a running service', () => {
    render(<DeviceDetail peer={peer} available={false} service={fakeService()} onClose={vi.fn()} onClipboard={vi.fn()} />);
    expect(screen.getByRole('switch', { name: 'Send you text and links' })).toBeDisabled();
  });
  it('keeps outgoing sends available when both incoming grants are blocked', async () => {
    const user = userEvent.setup();
    const state = fakeService();
    render(<DeviceDetail peer={{ ...peer, permissions: { receiveFiles: false, receiveText: false } }} available service={state} onClose={vi.fn()} onClipboard={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Send files' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Send clipboard' })).toBeEnabled();
    await user.type(screen.getByRole('textbox', { name: 'Message or link' }), 'Still sending');
    await user.click(screen.getByRole('button', { name: 'Send text' }));
    expect(state.run).toHaveBeenCalledWith({ action: 'send_text', peerId: peer.id, text: 'Still sending', kind: 'text' }, `text:${peer.id}:text`);
  });
  it('sends the clipboard in one click', async () => {
    const user = userEvent.setup();
    const onClipboard = vi.fn();
    render(<DeviceDetail peer={peer} available service={fakeService()} onClose={vi.fn()} onClipboard={onClipboard} />);
    await user.click(screen.getByRole('button', { name: 'Send clipboard' }));
    expect(onClipboard).toHaveBeenCalledExactlyOnceWith(peer);
  });
  it('detects links instead of asking which kind of message it is', async () => {
    const user = userEvent.setup();
    const state = fakeService();
    render(<DeviceDetail peer={peer} available service={state} onClose={vi.fn()} onClipboard={vi.fn()} />);
    expect(screen.queryByRole('button', { name: 'Link' })).not.toBeInTheDocument();
    await user.type(screen.getByRole('textbox'), 'https://example.com/notes');
    await user.click(screen.getByRole('button', { name: 'Send link' }));
    expect(state.run).toHaveBeenCalledWith({ action: 'send_text', peerId: peer.id, text: 'https://example.com/notes', kind: 'link' }, `text:${peer.id}:link`);
  });
  it('asks before forgetting a device', async () => {
    const user = userEvent.setup();
    const state = fakeService();
    render(<DeviceDetail peer={peer} available service={state} onClose={vi.fn()} onClipboard={vi.fn()} />);
    await user.click(screen.getByRole('button', { name: 'Forget device' }));
    expect(screen.getByText('Forget My phone? It won’t be able to connect or send you anything until you add it again.')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Forget' }));
    expect(state.run).toHaveBeenCalledWith({ action: 'unpair', peerId: peer.id });
  });
  it('disables file, clipboard and text actions when an online device drops offline', () => {
    const props = { available: true, service: fakeService(), onClose: vi.fn(), onClipboard: vi.fn() };
    const { rerender } = render(<DeviceDetail peer={peer} {...props} />);
    expect(screen.getByRole('button', { name: 'Send files' })).toBeEnabled();
    rerender(<DeviceDetail peer={{ ...peer, online: false }} {...props} />);
    expect(screen.getByRole('button', { name: 'Send files' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Send clipboard' })).toBeDisabled();
    expect(screen.getByRole('textbox')).toBeDisabled();
    expect(screen.getByText(/My phone is offline/)).toBeVisible();
  });
});

describe('model rules', () => {
  it('checks the UTF-8 byte limit for multibyte clipboard and text shares', () => {
    expect(shareableText(' ')).toBe(false);
    expect(shareableText('a'.repeat(32_768))).toBe(true);
    expect(shareableText('a'.repeat(32_769))).toBe(false);
    expect(shareableText('😊'.repeat(8192))).toBe(true);
    expect(shareableText('😊'.repeat(8193))).toBe(false);
  });
  it('uses the engine’s name rule: 1–64 characters, trimmed, no control characters', () => {
    expect(nameProblem('Pixel 9')).toBe('');
    expect(nameProblem('  Pixel 9  ')).toBe('');
    expect(nameProblem('é'.repeat(64))).toBe('');
    expect(nameProblem('😊'.repeat(64))).toBe('');
    expect(nameProblem('😊'.repeat(65))).not.toBe('');
    expect(nameProblem('   ')).not.toBe('');
    expect(nameProblem('line\nbreak')).not.toBe('');
  });
  it('detects web links only', () => {
    expect(isLink('https://example.com')).toBe(true);
    expect(isLink(' http://example.com/a?b ')).toBe(true);
    expect(isLink('example.com')).toBe(false);
    expect(isLink('see https://example.com')).toBe(false);
    expect(isLink('javascript:alert(1)')).toBe(false);
  });
  it('shows when an offline device was last seen', () => {
    const now = 1_000_000;
    expect(deviceStatus(true, { ...peer, online: true })).toBe('Connected');
    expect(deviceStatus(true, { ...peer, online: false, lastSeen: now - 7200 }, now)).toBe('Offline · seen 2 h ago');
    expect(deviceStatus(false, { ...peer, online: true, lastSeen: now - 30 }, now)).toBe('Offline · seen just now');
    expect(deviceStatus(true, { ...peer, online: false, lastSeen: 0 }, now)).toBe('Offline');
  });
  it('requires a verified, online peer and a running service', () => {
    expect(canSend(true, peer)).toBe(true);
    expect(canSend(true, { ...peer, paired: false })).toBe(false);
    expect(canSend(true, { ...peer, online: false })).toBe(false);
    expect(canSend(false, peer)).toBe(false);
    expect(canSend(true)).toBe(false);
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
