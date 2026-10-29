import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Action, BatchEnvelope, GroupSend, ServiceResponse, PairingCode } from './model';
import type { ServiceFrame } from './store';
import { t } from './i18n';

export const nativeAvailable = isTauri();
const desktopOnly = () => new Error(t('error.desktopOnly'));
export async function createPairingCode(): Promise<PairingCode> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<PairingCode>('create_pairing_code');
}
export async function revokePairingCode(invitationId: string): Promise<void> {
  if (!nativeAvailable) return;
  return invoke<void>('revoke_pairing_code', { invitationId });
}
export async function snapshot(): Promise<ServiceResponse> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<ServiceResponse>('service_snapshot');
}
/** Receive pushed state: one snapshot, then event batches, in order. */
export function subscribe(onFrame: (frame: ServiceFrame) => void): () => void {
  if (!nativeAvailable) return () => {};
  let active = true;
  const subscriptionId = crypto.randomUUID();
  const channel = new Channel<ServiceFrame>();
  channel.onmessage = (frame) => { if (active) onFrame(frame); };
  const started = invoke<void>('subscribe_service', { channel, subscriptionId });
  started.catch(() => { if (active) onFrame({ type: 'unavailable', error: t('error.serviceUnreachable') }); });
  return () => {
    if (!active) return;
    active = false;
    // Wait for registration so cleanup also works when an effect unmounts
    // before its native command has run.
    void started.then(() => invoke<void>('unsubscribe_service', { subscriptionId })).catch(() => {});
  };
}
export async function perform(action: Action): Promise<ServiceResponse> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<ServiceResponse>('service_action', { request: action });
}
export async function selectFiles(peerId: string): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<BatchEnvelope>('select_files', { peerId });
}
/** One file for a nearby device receiving from guests; null when nothing was chosen. */
export async function selectFileAsGuest(address: string): Promise<string | null> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<string | null>('select_file_as_guest', { address });
}
/** Files for every device in a group; returns what happened per file and device. */
export async function selectFilesForGroup(groupId: string): Promise<GroupSend[][]> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<GroupSend[][]>('select_files_for_group', { groupId });
}
/** One folder, sent whole, to a device that receives folders. */
export async function selectFolder(peerId: string): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<BatchEnvelope>('select_folder', { peerId });
}
/** Send files the OS dropped on the window. Paths stay native; only the drop ID crosses. */
export async function sendDropped(dropId: string, peerId: string): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<BatchEnvelope>('send_dropped', { dropId, peerId });
}
export async function batchSnapshot(): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<BatchEnvelope>('batch_snapshot');
}
export async function cancelBatch(batchId: string): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<BatchEnvelope>('cancel_batch', { batchId });
}
export async function readClipboard(): Promise<string> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<string>('read_clipboard');
}
export async function writeClipboard(text: string): Promise<void> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<void>('write_clipboard', { text });
}
export async function connectionAddresses(): Promise<string[]> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<string[]>('connection_addresses');
}
export interface NetworkReport { networkProfile: 'public' | 'private' | 'domain' | null; firewallRule: boolean | null; tailscale: boolean }
export async function networkReport(): Promise<NetworkReport> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<NetworkReport>('network_report');
}
/** Open, or show in its folder, a file this PC received. */
export async function openReceived(transferId: string, reveal: boolean): Promise<void> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<void>('open_received', { transferId, reveal });
}
export async function openReceiveFolder(): Promise<void> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<void>('open_receive_folder');
}
/** Opens only a link that arrived as a message, by its ID. */
export async function openLink(messageId: string): Promise<void> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<void>('open_link', { messageId });
}
export interface HostSettings { autostart: boolean; notifications: boolean; globalShortcut: boolean; tray?: boolean }
export async function hostSettings(): Promise<HostSettings> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<HostSettings>('host_settings');
}
/** Only offered where the desktop shows no tray icon to quit from. */
export async function quitApp(): Promise<void> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<void>('quit_app');
}
export async function setHostSettings(change: Partial<HostSettings>): Promise<HostSettings> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<HostSettings>('set_host_settings', { change });
}
/** `pick`: files from a file manager's Send to, waiting for a device to be chosen. */
export interface DropEvent { type: 'over' | 'leave' | 'drop' | 'pick'; id?: string; count?: number; x?: number; y?: number }
/** Files dragged over or dropped on the window, from the native drop handler. */
export function onDrop(handler: (event: DropEvent) => void): () => void {
  if (!nativeAvailable) return () => {};
  let stop: (() => void) | undefined;
  let active = true;
  void listen<DropEvent>('oneconnect://drop', (event) => handler(event.payload)).then((unlisten) => { if (active) stop = unlisten; else unlisten(); });
  return () => { active = false; stop?.(); };
}
/** Deep links from notifications, the tray and `oneconnect://` URLs. */
export function onNavigate(handler: (target: string) => void): () => void {
  if (!nativeAvailable) return () => {};
  let stop: (() => void) | undefined;
  let active = true;
  void listen<string>('oneconnect://navigate', (event) => handler(event.payload)).then((unlisten) => { if (active) stop = unlisten; else unlisten(); });
  return () => { active = false; stop?.(); };
}

export async function publishLibraryFiles(photos: boolean): Promise<ServiceResponse> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<ServiceResponse>('publish_library_files', { photos });
}
/** Quick actions of the person's own and shared folders, kept by the background service. */
export type ShareSide = 'left' | 'right' | 'top' | 'bottom';
export interface PcSettings { commands: { name: string; command: string }[]; folders: string[]; share?: { peerId: string; side: ShareSide } | null; bluetooth?: boolean; dualLinks?: boolean }
export async function pcSettings(): Promise<PcSettings> {
  if (!nativeAvailable) throw desktopOnly();
  return invoke<PcSettings>('pc_settings');
}
export async function setPcSettings(settings: PcSettings): Promise<PcSettings> {
  return invoke<PcSettings>('set_pc_settings', { settings });
}
export async function addSharedFolder(): Promise<PcSettings> {
  return invoke<PcSettings>('add_shared_folder');
}
export async function libraryPreview(itemId?: string, transferId?: string): Promise<string> {
  return invoke<string>('library_preview', { itemId: itemId ?? null, transferId: transferId ?? null });
}
