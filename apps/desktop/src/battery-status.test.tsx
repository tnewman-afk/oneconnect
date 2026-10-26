import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import BatteryStatus from './BatteryStatus';
import DeviceSettings from './DeviceSettings';
import type { Peer, PeerBattery, Snapshot } from './model';
import { fakeService } from './test-service';

const now = 1_800_000_000;
const battery: PeerBattery = { level: 72, charging: true, updatedAt: now };
const data: Snapshot = { localDevice: { id: 'pc', name: 'PC', platform: 'windows', port: 45454 }, peers: [], pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '' };
const base = { data, nickname: '', onNickname: vi.fn(), onBack: vi.fn(), onForgotten: vi.fn(), onCopy: vi.fn() };
const peer: Peer = { id: 'phone', name: 'My phone', platform: 'android', address: '192.168.1.2:53317', paired: true, online: true, lastSeen: now, permissions: { receiveFiles: true, receiveText: true }, battery };
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
beforeEach(() => { vi.spyOn(Date, 'now').mockReturnValue(now * 1000); });
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe('current device battery', () => {
  it('shows the received level and charging state with one accessible label', () => {
    render(<BatteryStatus peer={peer} available detail />);
    expect(screen.getByRole('img', { name: 'Battery 72%, charging' })).toBeVisible();
    expect(screen.getByText('Charging')).toBeVisible();
    expect(screen.getByText('72%')).toBeVisible();
  });
  it('identifies low battery without using colour alone and keeps zero visible', () => {
    render(<BatteryStatus peer={{ ...peer, battery: { ...battery, level: 0, charging: false } }} available detail />);
    expect(screen.getByRole('img', { name: 'Battery 0%, low battery' })).toBeVisible();
    expect(screen.getByText('Low battery')).toBeVisible();
  });
  it.each([
    { label: 'offline', patch: { online: false } },
    { label: 'unpaired', patch: { paired: false } },
    { label: 'missing', patch: { battery: undefined } },
    { label: 'batteryless', patch: { battery: null } },
    { label: 'stale', patch: { battery: { ...battery, updatedAt: now - 121 } } },
    { label: 'future', patch: { battery: { ...battery, updatedAt: now + 1 } } },
    { label: 'above 100', patch: { battery: { ...battery, level: 101 } } },
    { label: 'negative', patch: { battery: { ...battery, level: -1 } } },
    { label: 'fractional', patch: { battery: { ...battery, level: 42.5 } } },
    { label: 'non-finite', patch: { battery: { ...battery, level: Number.NaN } } },
    { label: 'invalid charging', patch: { battery: { ...battery, charging: 'true' as unknown as boolean } } },
    { label: 'invalid timestamp', patch: { battery: { ...battery, updatedAt: Number.NaN } } },
  ])('hides $label battery data, including data cached by an older service', ({ patch }) => {
    render(<BatteryStatus peer={{ ...peer, ...patch }} available />);
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
  });
  it('hides cached battery data when the local service disconnects or the reading expires', () => {
    const { rerender } = render(<BatteryStatus peer={peer} available />);
    expect(screen.getByRole('img')).toBeVisible();
    rerender(<BatteryStatus peer={peer} available={false} />);
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
    vi.mocked(Date.now).mockReturnValue((now + 121) * 1000);
    rerender(<BatteryStatus peer={peer} available />);
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
  });
});

describe('battery sharing consent', () => {
  it('defaults a missing grant to off and changes only the battery grant for an offline device', async () => {
    const user = userEvent.setup();
    const state = fakeService();
    const offline = { ...peer, online: false };
    const props = { ...base, available: true, service: state };
    const { rerender } = render(<DeviceSettings peer={offline} {...props} />);
    const grants = screen.getByRole('region', { name: 'My phone can' });
    const toggle = within(grants).getByRole('switch', { name: 'See your battery' });
    expect(toggle).not.toBeChecked();
    expect(toggle).toBeEnabled();
    await user.click(toggle);
    expect(state.run).toHaveBeenCalledWith({ action: 'set_permission', peerId: peer.id, permission: 'battery', value: 'allow' });
    expect(toggle).not.toBeChecked();
    expect(within(grants).getByRole('radio', { name: 'Accept automatically' })).toBeChecked();
    expect(within(grants).getByRole('switch', { name: 'Send you text and links' })).toBeChecked();
    rerender(<DeviceSettings peer={{ ...offline, permissions: { ...offline.permissions, shareBattery: true } }} {...props} />);
    expect(screen.getByRole('switch', { name: 'See your battery' })).toBeChecked();
    await user.click(screen.getByRole('switch', { name: 'See your battery' }));
    expect(state.run).toHaveBeenLastCalledWith({ action: 'set_permission', peerId: peer.id, permission: 'battery', value: 'block' });
  });
  it('keeps the confirmed grant after a failed save, and blocks changes while saving or without a trusted connection', async () => {
    const user = userEvent.setup();
    const run = vi.fn().mockResolvedValue(undefined);
    const granted = { ...peer, permissions: { ...peer.permissions, shareBattery: true } };
    const key = `permission:${peer.id}:battery`;
    const props = { ...base, peer: granted, available: true, service: fakeService(run) };
    const { rerender } = render(<DeviceSettings {...props} />);
    await user.click(screen.getByRole('switch', { name: 'See your battery' }));
    expect(screen.getByRole('switch', { name: 'See your battery' })).toBeChecked();
    rerender(<DeviceSettings {...props} service={fakeService(run, { pending: [key], errors: { [key]: 'Could not save.' } })} />);
    await user.click(screen.getByRole('switch', { name: 'See your battery' }));
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save.');
    rerender(<DeviceSettings {...props} available={false} />);
    expect(screen.getByRole('switch', { name: 'See your battery' })).toBeDisabled();
    rerender(<DeviceSettings {...props} peer={{ ...granted, paired: false }} />);
    expect(screen.getByRole('switch', { name: 'See your battery' })).toBeDisabled();
    expect(run).toHaveBeenCalledTimes(1);
  });
  it('offers consent on a batteryless computer without inventing a level', () => {
    render(<DeviceSettings {...base} peer={{ ...peer, battery: null }} localBattery={null} available service={fakeService()} />);
    expect(screen.getByRole('switch', { name: 'See your battery' })).toBeEnabled();
    expect(screen.getByText('This PC isn’t reporting a battery. Sharing starts when one is available.')).toBeVisible();
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
  });
});
