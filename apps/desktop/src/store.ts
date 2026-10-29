import type { DeviceGroup, FileOffer, GrantRequest, InvitationMatchState, LocalBattery, LocalDevice, Message, PairingRequest, Peer, RemoteLibrary, ChannelState, DeviceAction, RemoteMedia, RemoteStatus, SharedItem, Snapshot, Transfer } from './model';

/** Mirrors crates/core/src/events.rs. Lists are keyed upserts and removals. */
export type EngineEvent =
  | { type: 'groups'; groups: DeviceGroup[] }
  | { type: 'guestWindow'; until: number | null }
  | { type: 'localDevice'; device: LocalDevice }
  | { type: 'localBattery'; status: LocalBattery | null }
  | { type: 'discovery'; running: boolean }
  | { type: 'receiveDirectory'; path: string }
  | { type: 'invitationMatch'; value: InvitationMatchState | null }
  | { type: 'peer'; peer: Peer }
  | { type: 'peerRemoved'; id: string }
  | { type: 'pairingRequest'; request: PairingRequest }
  | { type: 'pairingRequestRemoved'; id: string }
  | { type: 'transfer'; transfer: Transfer }
  | { type: 'transferRemoved'; id: string }
  | { type: 'message'; message: Message }
  | { type: 'messageRemoved'; id: string }
  | { type: 'grantRequest'; request: GrantRequest }
  | { type: 'grantRequestRemoved'; id: string }
  | { type: 'sharedItems'; items: SharedItem[] }
  | { type: 'library'; library: RemoteLibrary }
  | { type: 'libraryRemoved'; peerId: string }
  | { type: 'media'; media: RemoteMedia }
  | { type: 'mediaRemoved'; peerId: string }
  | { type: 'status'; status: RemoteStatus }
  | { type: 'statusRemoved'; peerId: string }
  | { type: 'historyRetention'; days: number }
  | { type: 'fileOffer'; offer: FileOffer }
  | { type: 'fileOfferRemoved'; id: string }
  | { type: 'action'; action: DeviceAction }
  | { type: 'actionRemoved'; id: string }
  | { type: 'channel'; state: ChannelState }
  | { type: 'channelRemoved'; id: string };

/** Frames pushed by the native host over one ordered channel. */
export type ServiceFrame =
  | { type: 'snapshot'; revision: number; snapshot: Snapshot }
  | { type: 'events'; base: number; revision: number; events: EngineEvent[] }
  | { type: 'unavailable'; error: string };

function upsert<T>(items: readonly T[] | undefined, item: T, key: (value: T) => string): T[] {
  const list = items ?? [];
  const index = list.findIndex((existing) => key(existing) === key(item));
  if (index < 0) return [...list, item];
  const next = list.slice();
  next[index] = item;
  return next;
}

export function applyEvents(snapshot: Snapshot, events: readonly EngineEvent[]): Snapshot {
  let next = snapshot;
  for (const event of events) {
    switch (event.type) {
      case 'localDevice': next = { ...next, localDevice: event.device }; break;
      case 'localBattery': next = { ...next, localBattery: event.status }; break;
      case 'discovery': next = { ...next, discoveryRunning: event.running }; break;
      case 'receiveDirectory': next = { ...next, receiveDirectory: event.path }; break;
      case 'invitationMatch': next = { ...next, invitationMatch: event.value }; break;
      case 'peer': next = { ...next, peers: upsert(next.peers, event.peer, (p) => p.id) }; break;
      case 'peerRemoved': next = { ...next, peers: next.peers.filter((p) => p.id !== event.id) }; break;
      case 'pairingRequest': next = { ...next, pairingRequests: upsert(next.pairingRequests, event.request, (r) => r.id) }; break;
      case 'pairingRequestRemoved': next = { ...next, pairingRequests: next.pairingRequests.filter((r) => r.id !== event.id) }; break;
      case 'transfer': next = { ...next, transfers: upsert(next.transfers, event.transfer, (t) => t.id) }; break;
      case 'transferRemoved': next = { ...next, transfers: next.transfers.filter((t) => t.id !== event.id) }; break;
      case 'message': next = { ...next, messages: upsert(next.messages, event.message, (m) => m.id) }; break;
      case 'messageRemoved': next = { ...next, messages: next.messages.filter((m) => m.id !== event.id) }; break;
      case 'grantRequest': next = { ...next, grantRequests: upsert(next.grantRequests, event.request, (r) => r.id) }; break;
      case 'grantRequestRemoved': next = { ...next, grantRequests: (next.grantRequests ?? []).filter((r) => r.id !== event.id) }; break;
      case 'sharedItems': next = { ...next, sharedItems: event.items }; break;
      case 'groups': next = { ...next, groups: event.groups }; break;
      case 'guestWindow': next = { ...next, guestUntil: event.until }; break;
      case 'library': next = { ...next, libraries: upsert(next.libraries, event.library, (l) => l.peerId) }; break;
      case 'libraryRemoved': next = { ...next, libraries: (next.libraries ?? []).filter((l) => l.peerId !== event.peerId) }; break;
      case 'media': next = { ...next, media: upsert(next.media, event.media, (m) => m.peerId) }; break;
      case 'mediaRemoved': next = { ...next, media: (next.media ?? []).filter((m) => m.peerId !== event.peerId) }; break;
      case 'status': next = { ...next, statuses: upsert(next.statuses ?? [], event.status, (s) => s.peerId) }; break;
      case 'statusRemoved': next = { ...next, statuses: (next.statuses ?? []).filter((s) => s.peerId !== event.peerId) }; break;
      case 'historyRetention': next = { ...next, historyRetentionDays: event.days }; break;
      case 'fileOffer': next = { ...next, fileOffers: upsert(next.fileOffers, event.offer, (o) => o.id) }; break;
      case 'fileOfferRemoved': next = { ...next, fileOffers: (next.fileOffers ?? []).filter((o) => o.id !== event.id) }; break;
      case 'action': next = { ...next, actions: upsert(next.actions, event.action, (a) => a.id) }; break;
      case 'actionRemoved': next = { ...next, actions: (next.actions ?? []).filter((a) => a.id !== event.id) }; break;
      case 'channel': next = { ...next, channels: upsert(next.channels, event.state, (s) => s.id) }; break;
      case 'channelRemoved': next = { ...next, channels: (next.channels ?? []).filter((s) => s.id !== event.id) }; break;
    }
  }
  return next;
}

export interface StoreState { revision: number; snapshot?: Snapshot; available: boolean; error: string }

/**
 * One revisioned copy of engine state for the whole UI. Frames at or below
 * the current revision are ignored; a gap asks the host for a fresh snapshot.
 */
export class ServiceStore {
  private state: StoreState = { revision: -1, available: false, error: '' };
  private listeners = new Set<() => void>();
  private waiters: Array<{ revision: number; resolve: () => void }> = [];
  private onGap: () => void = () => {};
  /** Called when events skip a revision; the owner fetches a fresh snapshot. */
  setGapHandler(handler: () => void) { this.onGap = handler; }
  subscribe = (listener: () => void) => { this.listeners.add(listener); return () => { this.listeners.delete(listener); }; };
  getState = () => this.state;
  private publish(next: StoreState) {
    this.state = next;
    this.waiters = this.waiters.filter((waiter) => { if (next.revision >= waiter.revision) { waiter.resolve(); return false; } return true; });
    this.listeners.forEach((listener) => listener());
  }
  accept(frame: ServiceFrame) {
    if (frame.type === 'unavailable') { this.publish({ ...this.state, available: false, error: frame.error }); return; }
    if (frame.type === 'snapshot') {
      if (frame.revision < this.state.revision && this.state.available) return;
      this.publish({ revision: frame.revision, snapshot: frame.snapshot, available: true, error: '' });
      return;
    }
    if (frame.revision <= this.state.revision) return;
    if (!this.state.snapshot || frame.base !== this.state.revision) { this.onGap(); return; }
    this.publish({ revision: frame.revision, snapshot: applyEvents(this.state.snapshot, frame.events), available: true, error: '' });
  }
  /** A response snapshot is newer only if its revision is. */
  acceptResponse(revision: number | undefined, snapshot: Snapshot | undefined) {
    if (snapshot && revision !== undefined && revision > this.state.revision) this.publish({ revision, snapshot, available: true, error: '' });
    else if (snapshot && revision === undefined && !this.state.snapshot) this.publish({ revision: this.state.revision, snapshot, available: true, error: '' });
  }
  /** Resolves when the store reflects at least this revision. */
  reached(revision: number): Promise<void> {
    if (this.state.revision >= revision) return Promise.resolve();
    return new Promise((resolve) => this.waiters.push({ revision, resolve }));
  }
}
