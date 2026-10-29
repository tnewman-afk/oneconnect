// SPDX-License-Identifier: GPL-3.0-only
import { describe, expect, it } from 'vitest';
import { applyEvents } from './store';
import { activityOf } from './model';
import type { Snapshot } from './model';

const base = { localDevice: { id: 'pc', name: 'PC', port: 1 }, peers: [], pairingRequests: [], transfers: [], messages: [], discoveryRunning: true, receiveDirectory: '' } as unknown as Snapshot;

describe('applyEvents', () => {
  it('follows rings and keep-awakes as they start and end', () => {
    const ring = { id: 'in:p:ring', peerId: 'p', kind: 'ring' as const, incoming: true, since: 1 };
    const ringing = applyEvents(base, [{ type: 'action', action: ring }]);
    expect(ringing.actions).toEqual([ring]);
    expect(applyEvents(ringing, [{ type: 'actionRemoved', id: ring.id }]).actions).toEqual([]);
  });
  it('keeps what devices share over channels by id', () => {
    const volume = { id: 'p/volume/output', peerId: 'p', channel: 'volume', key: 'output', body: { level: 40, muted: false }, updatedAt: 1 };
    let next = applyEvents(base, [{ type: 'channel', state: volume }]);
    next = applyEvents(next, [{ type: 'channel', state: { ...volume, body: { level: 50, muted: false } } }]);
    expect(next.channels).toHaveLength(1);
    expect(next.channels?.[0].body).toEqual({ level: 50, muted: false });
    expect(applyEvents(next, [{ type: 'channelRemoved', id: volume.id }]).channels).toEqual([]);
  });
  it('shows a folder as one Activity entry, not one per file', () => {
    const row = { peerId: 'p', totalBytes: 8, transferredBytes: 8, direction: 'receive', status: 'complete', startedAt: 1 };
    const snapshot = { ...base, transfers: [
      { ...row, id: 'f', fileName: 'Holiday', folder: 'f' },
      { ...row, id: 'c1', fileName: 'Holiday/beach.jpg', folder: 'f' },
      { ...row, id: 'c2', fileName: 'Holiday/day 2/map.png', folder: 'f' },
      { ...row, id: 'plain', fileName: 'report.pdf' },
    ] } as Snapshot;
    expect(activityOf(snapshot, 'p').map((entry) => entry.id)).toEqual(['f', 'plain']);
  });
});
