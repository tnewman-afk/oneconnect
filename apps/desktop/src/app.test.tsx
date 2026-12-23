import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Peer, Snapshot } from './model';
import App from './App';
import * as service from './service';
import type { DropEvent } from './service';
import type { ServiceFrame } from './store';

vi.mock('./service', async () => (await import('./test-service')).serviceMock());
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = vi.fn(function (this: HTMLDialogElement) { this.setAttribute('open', ''); });
  HTMLDialogElement.prototype.close = vi.fn(function (this: HTMLDialogElement) { this.removeAttribute('open'); });
});
const now = Math.floor(Date.now() / 1000);
const phone: Peer = { id: 'phone', name: 'Pixel 9', platform: 'android', deviceType: 'phone', address: '192.168.1.2:45454', paired: true, online: true, lastSeen: now, permissions: { receiveFiles: true, receiveText: true }, battery: { level: 78, charging: true, updatedAt: now }, grantsFromPeer: ['files', 'text', 'battery'] };
const data: Snapshot = {
  localDevice: { id: 'computer', name: 'Studio', platform: 'windows', port: 45454 },
  peers: [], pairingRequests: [], messages: [], discoveryRunning: true, receiveDirectory: '/Downloads/OneConnect',
  transfers: [{ id: 'delivered', peerId: 'phone', fileName: 'holiday.jpg', totalBytes: 2048, transferredBytes: 2048, direction: 'send', status: 'complete' }, { id: 'failed', peerId: 'phone', fileName: 'notes.txt', totalBytes: 1024, transferredBytes: 10, direction: 'send', status: 'failed' }],
};
let push: (frame: ServiceFrame) => void;
function start(snapshot: Snapshot) {
  vi.mocked(service.snapshot).mockResolvedValue({ ok: true, snapshot });
  vi.mocked(service.subscribe).mockImplementation((onFrame) => { push = onFrame; onFrame({ type: 'snapshot', revision: 1, snapshot }); return () => {}; });
}
beforeEach(() => {
  start(data);
  vi.mocked(service.batchSnapshot).mockResolvedValue({ revision: 0, picking: false, batch: null });
  vi.mocked(service.readClipboard).mockResolvedValue('Only after I ask');
  vi.mocked(service.connectionAddresses).mockResolvedValue(['192.168.1.10']);
  vi.mocked(service.hostSettings).mockResolvedValue({ autostart: true, notifications: true, globalShortcut: false });
  vi.mocked(service.networkReport).mockResolvedValue({ networkProfile: 'private', firewallRule: true, tailscale: false });
  vi.mocked(service.onDrop).mockReturnValue(() => {});
  vi.mocked(service.onNavigate).mockReturnValue(() => {});
  vi.mocked(service.openLink).mockResolvedValue(undefined);
  localStorage.clear();
});
afterEach(() => { cleanup(); vi.clearAllMocks(); });

describe('device-first desktop shell', () => {
  it('shows delivered and failed files in Activity, without vanity totals', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Activity' }));
    expect(screen.getByRole('heading', { name: 'Activity' })).toBeVisible();
    expect(screen.getByText('Delivered')).toBeVisible();
    expect(screen.getByText('Couldn’t send')).toBeVisible();
    expect(screen.queryByText('Files delivered')).not.toBeInTheDocument();
  });
  it('replaces slogans and the hero with a plain empty state', async () => {
    render(<App />);
    expect(await screen.findByText('No devices yet')).toBeVisible();
    expect(screen.queryByText(/Connect your/)).not.toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Add device' }).length).toBeGreaterThan(0);
  });
  it('opens a device page with its status, battery and quick actions first', async () => {
    start({ ...data, peers: [phone] });
    render(<App />);
    expect(await screen.findByRole('heading', { level: 1, name: 'Pixel 9' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Pixel 9, Android phone, Connected, Battery 78%, charging' })).toHaveAttribute('aria-current', 'page');
    const actions = screen.getByRole('toolbar', { name: 'Quick actions' });
    expect(within(actions).getByRole('button', { name: 'Send files' })).toBeEnabled();
    expect(within(actions).getByRole('button', { name: 'Send clipboard' })).toBeEnabled();
    // Library and media aren't allowed by Pixel 9: one short row with Ask, never a disabled tab.
    expect(screen.queryByRole('tab', { name: 'Browse files' })).not.toBeInTheDocument();
    expect(screen.getByText('Browse files: Pixel 9 hasn’t shared any files with you.')).toBeVisible();
  });
  it('rings and locks a device that allows it, and shows a ring in progress', async () => {
    const user = userEvent.setup();
    const pc = { ...phone, capabilities: { ring: 1, lock: 1, awake: 1 }, grantsFromPeer: ['files', 'text', 'ring', 'lock'] };
    start({ ...data, peers: [pc] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    const view = render(<App />);
    const actions = await screen.findByRole('toolbar', { name: 'Do something on Pixel 9' });
    // Keep awake isn't allowed yet: no button, one Ask row instead.
    expect(within(actions).queryByRole('button', { name: 'Keep awake' })).not.toBeInTheDocument();
    expect(screen.getByText('Keep awake: Pixel 9 hasn’t allowed this.')).toBeVisible();
    await user.click(within(actions).getByRole('button', { name: 'Ring' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'request_action', peerId: 'phone', kind: 'ring', active: true });
    await user.click(within(actions).getByRole('button', { name: 'Lock' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'request_action', peerId: 'phone', kind: 'lock', active: true });
    view.unmount();
    start({ ...data, peers: [pc], actions: [{ id: 'out:phone:ring', peerId: 'phone', kind: 'ring', incoming: false, since: now }] });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Stop ringing' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'request_action', peerId: 'phone', kind: 'ring', active: false });
    expect(screen.getByText('Ringing Pixel 9…')).toBeVisible();
  });
  it('shows the phone status it shares, and offers to ask when it doesn’t', async () => {
    const sharing = { ...phone, capabilities: { 'status.share': 1 }, grantsFromPeer: ['files', 'text', 'status'] };
    start({ ...data, peers: [sharing], statuses: [{ peerId: 'phone', updatedAt: now, status: { signal: 3, network: 'cellular', ringer: 'vibrate', storageFree: 12e9, storageTotal: 128e9 } }] });
    const view = render(<App />);
    const line = await screen.findByLabelText('Pixel 9 status');
    for (const part of ['Mobile data', 'Signal 3 of 4', 'Vibrate', 'Storage free']) expect(line).toHaveTextContent(part);
    view.unmount();
    start({ ...data, peers: [{ ...sharing, grantsFromPeer: ['files', 'text'] }] });
    render(<App />);
    expect(await screen.findByText('See its status: Pixel 9 hasn’t allowed this.')).toBeVisible();
  });
  it('answers, dismisses and mutes the phone’s notifications, and copies a recent photo', async () => {
    const user = userEvent.setup();
    const sharing = { ...phone, capabilities: { 'notifications.share': 1, 'photos.share': 1, notifications: 1, photos: 1 }, grantsFromPeer: ['files', 'text', 'notifications', 'photos', 'media'] };
    const note = { app: 'com.chat', appName: 'Chat', title: 'Sam', text: 'Lunch?', time: now, actions: [{ index: 0, title: 'Reply', reply: true }, { index: 1, title: 'Mark read', reply: false }] };
    const photo = { id: 7, name: 'IMG_7.jpg', size: 10, taken: now, thumb: 'AA==' };
    start({ ...data, peers: [sharing], channels: [
      { id: 'phone/notifications/n1', peerId: 'phone', channel: 'notifications', key: 'n1', body: note, updatedAt: now },
      { id: 'phone/photos/recent:7', peerId: 'phone', channel: 'photos', key: 'recent:7', body: photo, updatedAt: now },
    ] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Copy IMG_7.jpg to this PC' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'photos', key: 'get', body: { id: 7 } });
    await user.click(screen.getByRole('tab', { name: 'Notifications' }));
    expect(screen.getByText('Lunch?')).toBeVisible();
    await user.type(screen.getByRole('textbox', { name: 'Reply to Sam' }), 'Sure');
    await user.click(screen.getByRole('button', { name: 'Send reply' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'reply', body: { key: 'n1', index: 0, text: 'Sure' } });
    await user.click(screen.getByRole('button', { name: 'Mark read' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'action', body: { key: 'n1', index: 1 } });
    await user.click(screen.getByRole('button', { name: 'Dismiss: Sam' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'dismiss', body: { key: 'n1' } });
    await user.click(screen.getByRole('button', { name: 'Don’t share Chat' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'mute', body: { app: 'com.chat' } });
  });
  it('shows the phone’s conversations and calls, answers a text and silences a ringing call', async () => {
    const user = userEvent.setup();
    const sharing = { ...phone, capabilities: { 'notifications.share': 1, 'notifications.calls': 1, notifications: 1 }, grantsFromPeer: ['files', 'text', 'notifications'] };
    const chat = { app: 'com.sms', appName: 'Messages', title: 'Climbing', text: 'Saturday?', time: now, kind: 'message', conversation: 'Climbing', group: true,
      messages: [{ from: 'Sam', text: 'Saturday?', time: now - 60 }, { from: null, text: 'Maybe', time: now - 30, image: false }, { from: 'Ali', text: '', time: now, image: true }],
      actions: [{ index: 0, title: 'Reply', reply: true }] };
    const call = { app: 'com.dialer', appName: 'Phone', title: '+44 7700 900123', person: 'Mum', text: 'Incoming call', time: now, kind: 'call', callType: 'incoming',
      actions: [{ index: 0, title: 'Decline', reply: false }, { index: 1, title: 'Answer', reply: false }] };
    const missed = { app: 'com.dialer', appName: 'Phone', title: 'Dentist', text: 'Missed call', time: now - 600, kind: 'missedCall', actions: [] };
    start({ ...data, peers: [sharing], channels: [
      { id: 'phone/notifications/m1', peerId: 'phone', channel: 'notifications', key: 'm1', body: chat, updatedAt: now },
      { id: 'phone/notifications/c1', peerId: 'phone', channel: 'notifications', key: 'c1', body: call, updatedAt: now },
      { id: 'phone/notifications/x1', peerId: 'phone', channel: 'notifications', key: 'x1', body: missed, updatedAt: now },
    ] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    expect(await screen.findByText('Mum is calling')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Answer' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'action', body: { key: 'c1', index: 1 } });
    await user.click(screen.getByRole('button', { name: 'Silence' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'silence', body: {} });
    await user.click(screen.getByRole('tab', { name: 'Messages' }));
    const conversation = screen.getByRole('listitem', { name: 'Conversation with Climbing' });
    expect(within(conversation).getByText('Sam')).toBeVisible();
    expect(within(conversation).getByText('You')).toBeVisible();
    expect(within(conversation).getByText('Sent a picture')).toBeVisible();
    await user.type(within(conversation).getByRole('textbox', { name: 'Reply to Climbing' }), 'Saturday works');
    await user.click(within(conversation).getByRole('button', { name: 'Send reply' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'notifications', key: 'reply', body: { key: 'm1', index: 0, text: 'Saturday works' } });
    // Conversations and the live call stay out of the notification list; a missed call stays in it.
    await user.click(screen.getByRole('tab', { name: 'Notifications' }));
    expect(screen.getByText('Missed call from Dentist')).toBeVisible();
    expect(screen.queryByRole('listitem', { name: 'Conversation with Climbing' })).not.toBeInTheDocument();
    expect(screen.queryByText('Incoming call')).not.toBeInTheDocument();
  });
  it('keeps a clipboard history to copy from again', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone], messages: [{ id: 'c1', peerId: 'phone', text: 'Wi-Fi code 4417', kind: 'clipboardSync', receivedAt: now, direction: 'receive' }],
      transfers: [{ id: 'img', peerId: 'phone', fileName: 'clipboard-1700000000.png', totalBytes: 10, transferredBytes: 10, direction: 'receive', status: 'complete', startedAt: now - 5 }] });
    vi.mocked(service.writeClipboard).mockResolvedValue(undefined);
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Activity' }));
    await user.click(screen.getByText('Clipboard history'));
    expect(screen.getByText('Image from Pixel 9')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Copy again: Wi-Fi code 4417' }));
    expect(service.writeClipboard).toHaveBeenCalledWith('Wi-Fi code 4417');
  });
  it('changes the volume of a device that lets this PC control its media', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [{ ...phone, grantsFromPeer: ['files', 'text', 'media'] }], channels: [{ id: 'phone/volume/output', peerId: 'phone', channel: 'volume', key: 'output', body: { level: 40, muted: false }, updatedAt: now }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('tab', { name: 'Media' }));
    expect(screen.getByRole('slider', { name: 'Volume' })).toHaveValue('40');
    await user.click(screen.getByRole('button', { name: 'Mute' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'volume', key: 'set', body: { muted: true } });
  });
  it('never offers Ring or Lock to a device that can’t do them', async () => {
    start({ ...data, peers: [{ ...phone, grantsFromPeer: ['files', 'text', 'ring', 'lock'] }] });
    render(<App />);
    await screen.findByRole('toolbar', { name: 'Quick actions' });
    expect(screen.queryByRole('toolbar', { name: 'Do something on Pixel 9' })).not.toBeInTheDocument();
  });
  it('shows who is ringing this PC everywhere, with Stop', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone], actions: [{ id: 'in:phone:ring', peerId: 'phone', kind: 'ring', incoming: true, since: now }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    const banner = await screen.findByRole('alert');
    expect(banner).toHaveTextContent('Pixel 9 is ringing this PC');
    await user.click(within(banner).getByRole('button', { name: 'Stop' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'stop_action', peerId: 'phone', kind: 'ring' });
  });
  it('reads the clipboard only when Send clipboard is chosen, and sends it in one click', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2, snapshot: { ...data, peers: [phone] } });
    render(<App />);
    const actions = await screen.findByRole('toolbar', { name: 'Quick actions' });
    expect(service.readClipboard).not.toHaveBeenCalled();
    await user.click(within(actions).getByRole('button', { name: 'Send clipboard' }));
    expect(service.readClipboard).toHaveBeenCalledTimes(1);
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'Only after I ask', kind: 'clipboard' });
    expect(await screen.findByText('Clipboard sent to Pixel 9.')).toBeVisible();
  });
  it('keeps text, links and files with a device in one thread, and opens links by message ID', async () => {
    const user = userEvent.setup();
    const messages = [{ id: 'link-1', peerId: 'phone', text: 'https://example.com/recipe', kind: 'link', receivedAt: now - 60, direction: 'receive' as const }, { id: 'text-1', peerId: 'phone', text: 'Meeting moved to 4', kind: 'text', receivedAt: now - 30, direction: 'send' as const, delivery: 'delivered' as const }];
    start({ ...data, peers: [phone], messages, transfers: [{ ...data.transfers[0], startedAt: now - 90 }] });
    render(<App />);
    const thread = await screen.findByRole('list', { name: 'Activity with Pixel 9' });
    const items = within(thread).getAllByRole('listitem').filter((item) => item.classList.contains('activity-item'));
    expect(items.map((item) => item.textContent)).toEqual([expect.stringContaining('holiday.jpg'), expect.stringContaining('example.com/recipe'), expect.stringContaining('Meeting moved to 4')]);
    expect(items[2]).toHaveTextContent('Text·Delivered');
    await user.click(within(items[1]).getByRole('button', { name: 'Open link from Pixel 9' }));
    expect(service.openLink).toHaveBeenCalledWith('link-1');
    await waitFor(() => expect(service.perform).toHaveBeenCalledWith({ action: 'mark_opened', messageId: 'link-1' }));
  });
  it('opens a link on a device that allows it, from the composer', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [{ ...phone, capabilities: { open: 1 }, grantsFromPeer: ['files', 'text', 'open'] }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2, result: 'm1' });
    render(<App />);
    const field = await screen.findByRole('textbox', { name: 'Message or link for Pixel 9' });
    await user.type(field, 'plain words');
    expect(screen.queryByRole('button', { name: 'Open on Pixel 9' })).not.toBeInTheDocument();
    await user.clear(field);
    await user.type(field, 'https://example.com/recipe');
    await user.click(screen.getByRole('button', { name: 'Open on Pixel 9' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'open_on_device', peerId: 'phone', url: 'https://example.com/recipe' });
  });
  it('sends from the composer with Enter and detects links', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    const field = await screen.findByRole('textbox', { name: 'Message or link for Pixel 9' });
    await user.type(field, 'https://example.com/notes');
    expect(screen.getByRole('button', { name: 'Send link' })).toBeEnabled();
    await user.keyboard('{Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'https://example.com/notes', kind: 'link' });
    await waitFor(() => expect(field).toHaveValue(''));
  });
  it('counts unread items until the device is opened', async () => {
    const user = userEvent.setup();
    const laptop: Peer = { ...phone, id: 'laptop', name: 'Work laptop', platform: 'windows', deviceType: 'laptop', battery: null, online: true };
    start({ ...data, transfers: [], peers: [laptop, phone], messages: [{ id: 'm1', peerId: 'phone', text: 'Hi', kind: 'text', receivedAt: now, direction: 'receive' }, { id: 'm2', peerId: 'phone', text: 'Again', kind: 'text', receivedAt: now, direction: 'receive' }] });
    render(<App />);
    const row = await screen.findByRole('button', { name: /^Pixel 9, Android phone, Connected, Battery 78%, charging, 2 new items$/ });
    await user.click(row);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Pixel 9, Android phone, Connected, Battery 78%, charging' })).toBeVisible());
  });
  it('locks this PC when a device leaves only after it is switched on', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Pixel 9 settings' }));
    const toggle = await screen.findByRole('switch', { name: 'Lock this PC automatically' });
    expect(toggle).not.toBeChecked();
    expect(screen.getByText('Locks as soon as Pixel 9 disconnects, unless you paused it there. Unlocking is always up to you.')).toBeVisible();
    await user.click(toggle);
    expect(service.perform).toHaveBeenCalledWith({ action: 'set_permission', peerId: 'phone', permission: 'proximity', value: 'allow' });
  });
  it('opens device settings with both directions and asks for missing access', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Pixel 9 settings' }));
    const can = screen.getByRole('region', { name: 'Pixel 9 can' });
    expect(within(can).getByRole('radio', { name: 'Accept automatically' })).toBeChecked();
    const youCan = screen.getByRole('region', { name: 'You can' });
    expect(within(youCan).getByText('Send it files')).toBeVisible();
    await user.click(within(youCan).getByRole('button', { name: 'Ask Pixel 9 to let you browse its shared files' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'request_grant', peerId: 'phone', feature: 'library' });
    await user.click(screen.getByRole('button', { name: 'Back to Pixel 9' }));
    expect(screen.getByRole('toolbar', { name: 'Quick actions' })).toBeVisible();
  });
  it('lets a phone see this PC’s notifications only on Linux', async () => {
    const user = userEvent.setup();
    start({ ...data, localDevice: { ...data.localDevice, platform: 'linux' }, peers: [phone] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Pixel 9 settings' }));
    const can = screen.getByRole('region', { name: 'Pixel 9 can' });
    expect(within(can).getByText('Notifications from other apps on this PC also show on Pixel 9. It can stop one app’s from showing.')).toBeVisible();
    await user.click(within(can).getByRole('switch', { name: /See your notifications/ }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'set_permission', peerId: 'phone', permission: 'notifications', value: 'allow' });
    cleanup();
    start({ ...data, localDevice: { ...data.localDevice, platform: 'windows' }, peers: [phone] });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Pixel 9 settings' }));
    expect(within(screen.getByRole('region', { name: 'Pixel 9 can' })).queryByRole('switch', { name: /See your notifications/ })).not.toBeInTheDocument();
  });
  it('browses the folders a phone shares and downloads a file', async () => {
    const user = userEvent.setup();
    vi.spyOn(crypto, 'randomUUID').mockReturnValueOnce('00000000-0000-4000-8000-000000000001').mockReturnValueOnce('00000000-0000-4000-8000-000000000002');
    const sharing = { ...phone, capabilities: { folders: 1 }, grantsFromPeer: ['files', 'text', 'library'] };
    const roots = { id: 'phone/folders/roots', peerId: 'phone', channel: 'folders', key: 'roots', body: { items: [{ id: 'p0', name: 'Camera' }] }, updatedAt: now };
    const snapshot = { ...data, peers: [sharing], channels: [roots] };
    start(snapshot);
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('tab', { name: 'Shared folders' }));
    await user.click(screen.getByRole('button', { name: 'Camera' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'folders', key: 'list', body: { request: '00000000-0000-4000-8000-000000000001', root: 'p0', path: '' } });
    const listing = (request: string, path: string, entries: unknown[]) => ({ id: `phone/folders/listing:${request}`, peerId: 'phone', channel: 'folders', key: `listing:${request}`, body: { request, root: 'p0', path, entries }, updatedAt: now });
    act(() => push({ type: 'snapshot', revision: 2, snapshot: { ...snapshot, channels: [roots, listing('00000000-0000-4000-8000-000000000001', '', [{ name: '2026', dir: true, size: 0 }, { name: 'IMG_1.jpg', dir: false, size: 2048 }])] } }));
    await user.click(await screen.findByRole('button', { name: '2026' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'folders', key: 'list', body: { request: '00000000-0000-4000-8000-000000000002', root: 'p0', path: '2026' } });
    await user.click(screen.getByRole('button', { name: 'Up one folder' }));
    act(() => push({ type: 'snapshot', revision: 3, snapshot: { ...snapshot, channels: [roots, listing(String(vi.mocked(crypto.randomUUID).mock.results.at(-1)?.value), '', [{ name: 'IMG_1.jpg', dir: false, size: 2048 }])] } }));
    await user.click(await screen.findByRole('button', { name: 'Download IMG_1.jpg' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'folders', key: 'get', body: { root: 'p0', path: 'IMG_1.jpg' } });
  });
  it('drives a phone like a TV remote once its remote control is on', async () => {
    const user = userEvent.setup();
    const remote = { ...phone, capabilities: { 'input.share': 1, 'input.remote': 1, input: 1 }, grantsFromPeer: ['files', 'text', 'input'] };
    start({ ...data, peers: [remote] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('tab', { name: 'Control' }));
    expect(await screen.findByText(/Turn on remote control on Pixel 9/)).toBeVisible();
    act(() => push({ type: 'snapshot', revision: 2, snapshot: { ...data, peers: [remote], channels: [{ id: 'phone/input/remote', peerId: 'phone', channel: 'input', key: 'remote', body: { ready: true }, updatedAt: now }] } }));
    await waitFor(() => expect(screen.queryByText(/Turn on remote control on Pixel 9/)).not.toBeInTheDocument());
    await user.click(screen.getByRole('button', { name: 'Back' }));
    await user.click(screen.getByRole('button', { name: 'Up' }));
    await user.click(screen.getByRole('button', { name: 'Play or pause' }));
    await waitFor(() => expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'input', key: 'key', body: { key: 'playPause' } }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'input', key: 'key', body: { key: 'back' } });
    expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'input', key: 'key', body: { key: 'up' } });
    const surface = screen.getByRole('button', { name: 'Touch area: click to tap that spot on Pixel 9' });
    surface.getBoundingClientRect = () => ({ left: 0, top: 0, width: 100, height: 200, right: 100, bottom: 200, x: 0, y: 0, toJSON: () => ({}) });
    await user.pointer({ keys: '[MouseLeft]', target: surface, coords: { clientX: 25, clientY: 150 } });
    await waitFor(() => expect(service.perform).toHaveBeenCalledWith({ action: 'channel_send', peerId: 'phone', channel: 'input', key: 'tap', body: { x: 0.25, y: 0.75 } }));
  });
  it('places a device beside this PC to share its mouse and keyboard', async () => {
    const user = userEvent.setup();
    const laptop: Peer = { ...phone, id: 'laptop', name: 'Laptop', platform: 'linux', deviceType: 'laptop', capabilities: { input: 1, 'input.share': 1 }, grantsFromPeer: ['files', 'text', 'input'] };
    start({ ...data, peers: [laptop] });
    const saved = { commands: [], folders: [] };
    vi.mocked(service.pcSettings).mockResolvedValue(saved);
    vi.mocked(service.setPcSettings).mockImplementation(async (settings) => settings);
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Laptop settings' }));
    const where = await screen.findByRole('combobox', { name: 'Share this PC’s mouse and keyboard' });
    expect(where).toHaveValue('off');
    await user.selectOptions(where, 'To the right');
    expect(service.setPcSettings).toHaveBeenCalledWith({ commands: [], folders: [], share: { peerId: 'laptop', side: 'right' } });
    await user.selectOptions(where, 'Off');
    expect(service.setPcSettings).toHaveBeenLastCalledWith({ commands: [], folders: [], share: null });
  });
  it('adds a device over Bluetooth and opens its pairing check when it answers', async () => {
    const user = userEvent.setup();
    const list = { available: true, enabled: true, devices: [{ address: 'AA:BB:CC:DD:EE:FF', name: 'Xiaomi 17 Pro Max', state: 'idle' }] };
    vi.mocked(service.perform).mockImplementation(async (action) => action.action === 'bluetooth_devices'
      ? { ok: true, result: JSON.stringify(list) } : { ok: true, revision: 2, result: 'dial-1' });
    render(<App />);
    await user.click((await screen.findAllByRole('button', { name: 'Add device' }))[0]);
    await user.click(await screen.findByRole('button', { name: 'Connect to Xiaomi 17 Pro Max over Bluetooth' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'bluetooth_connect', address: 'AA:BB:CC:DD:EE:FF' });
    const other = { id: 'r8', peerId: 'other', peerName: 'Xiaomi 17 Pro Max', verificationCode: '999 999', approvedLocally: false };
    act(() => push({ type: 'snapshot', revision: 2, snapshot: { ...data, pairingRequests: [other] } }));
    expect(screen.queryByText('999 999')).not.toBeInTheDocument();
    act(() => push({ type: 'snapshot', revision: 3, snapshot: { ...data, pairingRequests: [other, { id: 'r9', peerId: 'phone', peerName: 'Xiaomi 17 Pro Max', verificationCode: '482 913', approvedLocally: false, bluetoothAttempt: 'dial-1' }] } }));
    expect(await screen.findByText('482 913')).toBeVisible();
  });
  it('turns Bluetooth off for this PC from Settings', async () => {
    const user = userEvent.setup();
    vi.mocked(service.pcSettings).mockResolvedValue({ commands: [], folders: [] });
    vi.mocked(service.setPcSettings).mockImplementation(async (settings) => settings);
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    const toggle = await screen.findByRole('switch', { name: /Bluetooth when there’s no Wi‑Fi/ });
    await user.click(toggle);
    expect(service.setPcSettings).toHaveBeenCalledWith({ commands: [], folders: [], bluetooth: false });
    await user.type(screen.getByPlaceholderText('Action name'), 'Example');
    await user.type(screen.getByPlaceholderText('Command'), 'example');
    await user.click(screen.getByRole('button', { name: 'Add action' }));
    const commands = [{ name: 'Example', command: 'example' }];
    expect(service.setPcSettings).toHaveBeenLastCalledWith({ commands, folders: [], bluetooth: false });
    await user.click(toggle);
    expect(service.setPcSettings).toHaveBeenLastCalledWith({ commands, folders: [], bluetooth: true });
  });
  it('lets the person recover from a failed PC settings read', async () => {
    const user = userEvent.setup();
    vi.mocked(service.pcSettings).mockRejectedValueOnce(new Error('offline')).mockResolvedValue({ commands: [], folders: [] });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(await screen.findByRole('button', { name: 'Retry' }));
    expect(await screen.findByRole('switch', { name: /Bluetooth when/ })).toBeVisible();
  });
  it('keeps a nickname on this PC only', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Pixel 9 settings' }));
    await user.type(screen.getByRole('textbox', { name: 'Nickname' }), 'Mum’s phone{Enter}');
    expect(screen.getByRole('button', { name: /^Mum’s phone, Android phone/ })).toBeVisible();
    expect(service.perform).not.toHaveBeenCalledWith(expect.objectContaining({ action: 'rename_local' }));
  });
  it('asks before receiving a file from a device set to Ask each time', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone], fileOffers: [{ id: 'offer-1', peerId: 'phone', fileName: 'report.pdf', size: 2048, offeredAt: now }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    expect(await screen.findByText('Pixel 9 wants to send report.pdf')).toBeVisible();
    expect(screen.getByText('2.0 KB · Accept to save it to your received files.')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Accept' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'answer_file_offer', offerId: 'offer-1', accept: true });
  });
  it('keeps the composer open for an offline device so text goes out when it connects', async () => {
    const user = userEvent.setup();
    const offline = { ...phone, online: false, battery: null };
    start({ ...data, peers: [offline], messages: [{ id: 'q', peerId: 'phone', text: 'Later', kind: 'text', receivedAt: now, direction: 'send', delivery: 'queued' }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    const field = await screen.findByRole('textbox', { name: 'Message or link for Pixel 9' });
    expect(field).toBeEnabled();
    expect(field).toHaveAttribute('placeholder', 'Pixel 9 is offline. What you send now goes out when it connects.');
    expect(screen.getByRole('button', { name: 'Attach files' })).toBeEnabled();
    vi.mocked(service.selectFiles).mockResolvedValue({ revision: 1, picking: false, batch: null });
    await user.click(screen.getByRole('button', { name: 'Attach files' }));
    expect(service.selectFiles).toHaveBeenCalledWith('phone');
    expect(screen.getByText(/Sends when Pixel 9 connects/)).toBeVisible();
    await user.type(field, 'See you at 4{Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'See you at 4', kind: 'text' });
  });
  it('offers Send folder only to a device that takes folders, and picks one folder for it', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    const { unmount } = render(<App />);
    expect(await screen.findByRole('button', { name: 'Send files' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Send folder' })).toBeNull();
    unmount();
    start({ ...data, peers: [{ ...phone, capabilities: { 'files.folders': 1 } }] });
    vi.mocked(service.selectFolder).mockResolvedValue({ revision: 1, picking: false, batch: null });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Send folder' }));
    expect(service.selectFolder).toHaveBeenCalledWith('phone');
    expect(service.selectFiles).not.toHaveBeenCalled();
  });
  it('makes a group, chooses its devices and sends to all of them at once', async () => {
    const user = userEvent.setup();
    const laptop: Peer = { ...phone, id: 'laptop', name: 'Work laptop', deviceType: 'laptop', platform: 'windows', online: false };
    start({ ...data, peers: [phone, laptop] });
    vi.mocked(service.perform).mockImplementation(async (action) => action.action === 'create_group' ? { ok: true, revision: 2, result: 'g1' } : { ok: true, revision: 2 });
    const { unmount } = render(<App />);
    await user.click(await screen.findByRole('button', { name: 'New group' }));
    await user.type(screen.getByRole('textbox', { name: 'Group name' }), 'Home{Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'create_group', name: 'Home', members: [] });
    unmount();
    start({ ...data, peers: [phone, laptop], groups: [{ id: 'g1', name: 'Home', members: ['phone'] }] });
    vi.mocked(service.perform).mockImplementation(async (action) => action.action === 'send_text_to_group'
      ? { ok: true, revision: 3, result: JSON.stringify([{ peerId: 'phone', id: 'm1' }, { peerId: 'laptop', id: 'm2' }]) }
      : { ok: true, revision: 3 });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /^Home/ }));
    expect(screen.getByRole('heading', { name: 'Home' })).toBeVisible();
    expect(screen.getByRole('checkbox', { name: 'Pixel 9' })).toBeChecked();
    await user.click(screen.getByRole('checkbox', { name: 'Work laptop' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'set_group_members', groupId: 'g1', members: ['phone', 'laptop'] });
    await user.type(screen.getByRole('textbox', { name: 'Message or link for Home' }), 'Dinner at 7{Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text_to_group', groupId: 'g1', text: 'Dinner at 7', kind: 'text' });
    expect(await screen.findByText('Sent to 2 devices.')).toBeVisible();
    vi.mocked(service.selectFilesForGroup).mockResolvedValue([[{ peerId: 'phone', id: 't1' }, { peerId: 'laptop', error: 'Device is offline' }]]);
    await user.click(screen.getByRole('button', { name: 'Attach files' }));
    expect(service.selectFilesForGroup).toHaveBeenCalledWith('g1');
    expect(await screen.findByText('Sent to 1 device. 1 device couldn’t take it: Device is offline')).toBeVisible();
  });
  it('types on a phone that allows it, once its OneConnect keyboard is chosen', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [{ ...phone, capabilities: { 'input.share': 1 }, grantsFromPeer: ['files', 'text'] }] });
    const { unmount } = render(<App />);
    await screen.findByRole('button', { name: 'Send files' });
    expect(screen.queryByRole('textbox', { name: 'Type on Pixel 9' })).toBeNull();
    unmount();
    const typing = { ...phone, capabilities: { 'input.share': 1 }, grantsFromPeer: ['files', 'text', 'input'] };
    start({ ...data, peers: [typing] });
    const second = render(<App />);
    await user.click(await screen.findByRole('tab', { name: 'Control' }));
    expect(await screen.findByText(/To type on Pixel 9, choose the OneConnect keyboard/)).toBeVisible();
    expect(screen.queryByRole('textbox', { name: 'Type on Pixel 9' })).toBeNull();
    second.unmount();
    start({ ...data, peers: [typing], channels: [{ id: 'phone/input/keyboard', peerId: 'phone', channel: 'input', key: 'keyboard', body: { active: true }, updatedAt: now }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('tab', { name: 'Control' }));
    const pad = await screen.findByRole('textbox', { name: 'Type on Pixel 9' });
    expect(screen.getByText('Typing goes to the field selected on Pixel 9.')).toBeVisible();
    pad.focus();
    await user.keyboard('hi{Enter}');
    await user.tab();
    expect(pad).not.toHaveFocus();
    await waitFor(() => expect(service.perform).toHaveBeenCalledTimes(3));
    expect(vi.mocked(service.perform).mock.calls.map(([action]) => action)).toEqual([
      { action: 'channel_send', peerId: 'phone', channel: 'input', key: 'text', body: { text: 'h' } },
      { action: 'channel_send', peerId: 'phone', channel: 'input', key: 'text', body: { text: 'i' } },
      { action: 'channel_send', peerId: 'phone', channel: 'input', key: 'key', body: { key: 'enter' } },
    ]);
  });
  it('types straight away on a phone whose Shizuku helper switches keyboards itself', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [{ ...phone, capabilities: { 'input.share': 1 }, grantsFromPeer: ['files', 'text', 'input'] }], channels: [{ id: 'phone/input/autoKeyboard', peerId: 'phone', channel: 'input', key: 'autoKeyboard', body: { ready: true }, updatedAt: now }] });
    render(<App />);
    await user.click(await screen.findByRole('tab', { name: 'Control' }));
    expect(await screen.findByRole('textbox', { name: 'Type on Pixel 9' })).toBeEnabled();
    expect(screen.getByText(/It switches to the OneConnect keyboard by itself/)).toBeVisible();
  });
  it('shows an open guest window with Stop, and names a guest that isn’t paired', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone], guestUntil: now + 600, fileOffers: [{ id: 'g', peerId: 'stranger', fileName: 'menu.pdf', size: 2048, offeredAt: now, guestName: 'Sam’s laptop' }] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    expect(await screen.findByText(/Anyone nearby can send you files until/)).toBeVisible();
    expect(screen.getByText('Sam’s laptop, not paired, wants to send menu.pdf')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Stop' }));
    expect(service.perform).toHaveBeenCalledWith({ action: 'close_guest_window' });
  });
  it('runs actions from the command palette', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [phone] });
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await screen.findByRole('heading', { level: 1, name: 'Pixel 9' });
    await user.keyboard('{Control>}k{/Control}');
    const search = screen.getByRole('combobox', { name: 'Search devices, actions and settings' });
    await user.type(search, 'clipboard pixel');
    expect(screen.getByRole('option', { name: /Send clipboard to Pixel 9/ })).toHaveAttribute('aria-selected', 'true');
    await user.keyboard('{Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'send_text', peerId: 'phone', text: 'Only after I ask', kind: 'clipboard' });
  });
  it('edits the name in place with the current value filled in', async () => {
    const user = userEvent.setup();
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2, snapshot: { ...data, localDevice: { ...data.localDevice, name: 'Studio PC' } } });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    const field = screen.getByRole('textbox', { name: 'Name' });
    expect(field).toHaveValue('Studio');
    await user.clear(field);
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.type(field, '  Studio PC {Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'rename_local', name: 'Studio PC' });
    await waitFor(() => expect(field).toHaveValue('Studio PC'));
  });
  it('adds quick actions and shares folders from Settings', async () => {
    const user = userEvent.setup();
    vi.mocked(service.pcSettings).mockResolvedValue({ commands: [], folders: ['C:\\Users\\me\\Music'] });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(await screen.findByText('Music')).toBeVisible();
    await user.type(screen.getByRole('textbox', { name: 'Action name' }), 'Backup');
    await user.type(screen.getByRole('textbox', { name: 'Command' }), 'backup.cmd');
    await user.click(screen.getByRole('button', { name: 'Add action' }));
    expect(service.setPcSettings).toHaveBeenCalledWith({ commands: [{ name: 'Backup', command: 'backup.cmd' }], folders: ['C:\\Users\\me\\Music'] });
    await user.click(await screen.findByRole('button', { name: 'Stop sharing Music' }));
    expect(service.setPcSettings).toHaveBeenLastCalledWith({ commands: [{ name: 'Backup', command: 'backup.cmd' }], folders: [] });
  });
  it('renames from the sidebar with Enter, and Escape cancels', async () => {
    const user = userEvent.setup();
    vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Rename this PC' }));
    const field = screen.getByRole('textbox', { name: 'Name' });
    expect(field).toHaveValue('Studio');
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('textbox', { name: 'Name' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Rename this PC' }));
    await user.type(screen.getByRole('textbox', { name: 'Name' }), ' 2{Enter}');
    expect(service.perform).toHaveBeenCalledWith({ action: 'rename_local', name: 'Studio 2' });
  });
  it('is dark until another theme is chosen, and changes motion and text size', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('radio', { name: 'Light' }).closest('fieldset')).toHaveTextContent('Theme');
    expect(screen.getByRole('radio', { name: 'Dark' })).toBeChecked();
    expect(document.documentElement.dataset.theme).toBe('dark');
    await user.click(screen.getByRole('radio', { name: 'Light' }));
    expect(document.documentElement.dataset.theme).toBe('light');
    await user.click(screen.getByRole('radio', { name: 'Reduced' }));
    expect(document.documentElement.dataset.motion).toBe('reduced');
    await user.click(screen.getByRole('radio', { name: '125%' }));
    expect(document.documentElement.style.getPropertyValue('--text-scale')).toBe('1.25');
    expect(JSON.parse(localStorage.getItem('oneconnect.ui.v3')!)).toMatchObject({ theme: 'light', motion: 'reduced', textSize: 125 });
  });
  it('shows a privacy overview of what each device can do', async () => {
    const user = userEvent.setup();
    start({ ...data, peers: [{ ...phone, permissions: { receiveFiles: true, receiveText: false, shareBattery: true } }] });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(screen.getByText('Pixel 9 can send you files, see your battery')).toBeVisible();
  });
  it('turns start at sign-in off through the host', async () => {
    const user = userEvent.setup();
    vi.mocked(service.setHostSettings).mockResolvedValue({ autostart: false, notifications: true, globalShortcut: false });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    const toggle = await screen.findByRole('switch', { name: 'Start OneConnect when I sign in' });
    await waitFor(() => expect(toggle).toBeChecked());
    await user.click(toggle);
    expect(service.setHostSettings).toHaveBeenCalledWith({ autostart: false });
    expect(toggle).not.toBeChecked();
  });
  it('offers Quit in Settings only when the desktop shows no tray icon', async () => {
    const user = userEvent.setup();
    const { unmount } = render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await screen.findByRole('switch', { name: 'Start OneConnect when I sign in' });
    expect(screen.queryByRole('button', { name: 'Quit' })).not.toBeInTheDocument();
    unmount();
    vi.mocked(service.hostSettings).mockResolvedValue({ autostart: true, notifications: true, globalShortcut: false, tray: false });
    vi.mocked(service.quitApp).mockResolvedValue(undefined);
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(await screen.findByRole('button', { name: 'Quit' }));
    expect(service.quitApp).toHaveBeenCalled();
  });
  it('runs connection checks and explains a public Windows network', async () => {
    const user = userEvent.setup();
    vi.mocked(service.networkReport).mockResolvedValue({ networkProfile: 'public', firewallRule: true, tailscale: false });
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Help' }));
    expect(await screen.findByText(/Windows treats this network as public/)).toBeVisible();
    expect(screen.getByText('This PC can be reached at 192.168.1.10.')).toBeVisible();
  });
  it('announces items that arrive, politely', async () => {
    start({ ...data, peers: [phone] });
    render(<App />);
    await screen.findByRole('heading', { level: 1, name: 'Pixel 9' });
    await act(async () => { push({ type: 'events', base: 1, revision: 2, events: [{ type: 'message', message: { id: 'new', peerId: 'phone', text: 'Hello', kind: 'text', receivedAt: now, direction: 'receive' } }] }); });
    await waitFor(() => expect(screen.getByText('New message from Pixel 9.')).toBeInTheDocument(), { timeout: 2000 });
  });
  it('sends files dropped from the OS to the open device, by drop ID only', async () => {
    let dropped!: (event: DropEvent) => void;
    vi.mocked(service.onDrop).mockImplementation((handler) => { dropped = handler; return () => {}; });
    vi.mocked(service.sendDropped).mockResolvedValue({ revision: 1, picking: false, batch: null });
    start({ ...data, peers: [phone] });
    render(<App />);
    await screen.findByRole('heading', { level: 1, name: 'Pixel 9' });
    await act(async () => { dropped({ type: 'over' }); });
    expect(screen.getByText('Drop to send to Pixel 9')).toBeInTheDocument();
    await act(async () => { dropped({ type: 'drop', id: 'drop-1', count: 2 }); });
    expect(service.sendDropped).toHaveBeenCalledWith('drop-1', 'phone');
    expect(screen.queryByText('Drop to send to Pixel 9')).not.toBeInTheDocument();
  });
  it('asks which device gets files from a file manager’s Send to', async () => {
    const user = userEvent.setup();
    let dropped!: (event: DropEvent) => void;
    vi.mocked(service.onDrop).mockImplementation((handler) => { dropped = handler; return () => {}; });
    vi.mocked(service.sendDropped).mockResolvedValue({ revision: 1, picking: false, batch: null });
    start({ ...data, peers: [phone] });
    render(<App />);
    await screen.findByRole('heading', { level: 1, name: 'Pixel 9' });
    await act(async () => { dropped({ type: 'pick', id: 'send-to-1', count: 2 }); });
    const dialog = screen.getByRole('dialog', { name: 'Send 2 files to…' });
    await user.click(within(dialog).getByRole('button', { name: /Pixel 9/ }));
    expect(service.sendDropped).toHaveBeenCalledWith('send-to-1', 'phone');
  });
  it('allows a folder decision directly in the narrow device list', async () => {
    const user = userEvent.setup();
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({ matches: query.includes('max-width: 759px'), media: query, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
    try {
      start({ ...data, peers: [phone], fileOffers: [{ id: 'folder-1', peerId: 'phone', fileName: 'Photos', files: 12, size: 2048, offeredAt: now }] });
      vi.mocked(service.perform).mockResolvedValue({ ok: true, revision: 2 });
      render(<App />);
      expect(await screen.findByText(/Folder with 12 files/)).toBeVisible();
      expect(screen.getByRole('button', { name: 'Accept' })).toBeVisible();
      await user.click(screen.getByRole('button', { name: 'Decline' }));
      expect(service.perform).toHaveBeenCalledWith({ action: 'answer_file_offer', offerId: 'folder-1', accept: false });
    } finally { window.matchMedia = original; }
  });
  it('uses one pane in a narrow window, with Back to the device list', async () => {
    const user = userEvent.setup();
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({ matches: query.includes('max-width: 759px'), media: query, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
    try {
      start({ ...data, peers: [phone] });
      render(<App />);
      await user.click(await screen.findByRole('button', { name: /^Pixel 9, Android phone/ }));
      expect(screen.getByRole('heading', { level: 1, name: 'Pixel 9' })).toBeVisible();
      expect(screen.queryByRole('button', { name: 'Rename this PC' })).not.toBeInTheDocument();
      await user.click(screen.getByRole('button', { name: 'Back to devices' }));
      expect(screen.getByRole('button', { name: /^Pixel 9, Android phone/ })).toBeVisible();
    } finally { window.matchMedia = original; }
  });
});
