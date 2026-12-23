import { useRef, useState } from 'react';
import type { KeyboardEvent, ReactNode } from 'react';
import { Check, ClipboardPaste, FileUp, HelpCircle, History, LoaderCircle, Pencil, Plus, Settings2, Users, X } from 'lucide-react';
import { Brand, DeviceIcon, StatusDot, deviceTypeLabel, presenceOf } from './components';
import BatteryStatus from './BatteryStatus';
import { canQueue, canSend, currentBattery, deviceStatus, nameProblem } from './model';
import type { Peer, Snapshot } from './model';
import { t } from './i18n';
import { contextMenu } from './contextMenu';
import * as service from './service';

export type View = { kind: 'device'; id: string; settings?: boolean } | { kind: 'group'; id: string } | { kind: 'activity' } | { kind: 'settings' } | { kind: 'home' };
interface Props {
  notices?: ReactNode;
  data?: Snapshot;
  available: boolean;
  view: View;
  nicknames: Record<string, string>;
  unread: (peerId: string) => number;
  renamePending: boolean;
  renameError: string;
  filesBusy: boolean;
  onRename: (name: string) => Promise<boolean>;
  onClearRenameError: () => void;
  onSelect: (view: View) => void;
  onAdd: (peer?: Peer) => void;
  onHelp: () => void;
  onSendFiles: (peer: Peer) => void;
  onSendClipboard: (peer: Peer) => void;
  /** Creates a group and returns its id. */
  onCreateGroup: (name: string) => Promise<string | undefined>;
}

/** "Pixel 9, Android phone, Connected, battery 78%, charging, 2 new items" */
export function deviceAccessibleName(peer: Peer, available: boolean, name: string, unread: number): string {
  const parts = [name, deviceTypeLabel(peer.deviceType, peer.platform), deviceStatus(available, peer)];
  const battery = currentBattery(available, peer);
  if (battery) parts.push(battery.charging ? t('battery.levelCharging', { level: battery.level }) : t('battery.level', { level: battery.level }));
  if (unread > 0) parts.push(t('device.unread', { count: unread }));
  return parts.join(', ');
}

export default function Sidebar({ notices, data, available, view, nicknames, unread, renamePending, renameError, filesBusy, onRename, onClearRenameError, onSelect, onAdd, onHelp, onSendFiles, onSendClipboard, onCreateGroup }: Props) {
  const [editing, setEditing] = useState<string>();
  const [creating, setCreating] = useState<string>();
  const groups = data?.groups ?? [];
  const groupProblem = creating !== undefined && creating.trim() ? nameProblem(creating) : '';
  async function createGroup() {
    if (creating === undefined || !creating.trim() || groupProblem) return;
    const id = await onCreateGroup(creating.trim());
    if (id) { setCreating(undefined); onSelect({ kind: 'group', id }); }
  }
  const list = useRef<HTMLUListElement>(null);
  const peers = data?.peers.filter((peer) => peer.paired) ?? [];
  const nearby = data?.peers.filter((peer) => !peer.paired && !data.pairingRequests.some((request) => request.peerId === peer.id)) ?? [];
  const localName = data?.localDevice.name ?? '';
  const problem = editing !== undefined ? nameProblem(editing) : '';
  const selectedId = view.kind === 'device' ? view.id : undefined;
  async function save() {
    if (editing === undefined) return;
    if (problem || editing.trim() === localName) { if (!problem) setEditing(undefined); return; }
    if (await onRename(editing.trim())) setEditing(undefined);
  }
  /** Arrow keys move between devices; Tab moves on to the next region. */
  function rove(event: KeyboardEvent<HTMLButtonElement>) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const rows = [...(list.current?.querySelectorAll<HTMLButtonElement>('.device-row-main') ?? [])];
    const index = rows.indexOf(event.currentTarget);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? rows.length - 1 : Math.min(rows.length - 1, Math.max(0, index + (event.key === 'ArrowDown' ? 1 : -1)));
    event.preventDefault();
    rows[next]?.focus();
  }
  return <aside className="sidebar" aria-label={t('nav.sidebar')}>
    <div className="sidebar-brand"><Brand /></div>
    {notices}
    <section className="this-device" aria-label={t('local.thisPc')}>
      <span className="identity-label">{t('local.thisPc')}</span>
      {editing === undefined ? <div className="this-device-name"><strong title={localName}>{localName || t('local.starting')}</strong><button className="icon-button" disabled={!available} aria-label={t('local.rename')} onClick={() => { onClearRenameError(); setEditing(localName); }}><Pencil size={15} /></button></div>
        : <form className="this-device-edit" onSubmit={(event) => { event.preventDefault(); void save(); }}>
          <input aria-label={t('local.nameField')} value={editing} autoFocus maxLength={80} aria-invalid={Boolean(problem) || undefined} aria-describedby="sidebar-name-help" onChange={(event) => { setEditing(event.target.value); onClearRenameError(); }} onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); setEditing(undefined); } }} />
          <button className="icon-button" type="submit" aria-label={t('action.save')} disabled={Boolean(problem) || renamePending} aria-busy={renamePending || undefined}>{renamePending ? <LoaderCircle size={15} className="spin" /> : <Check size={15} />}</button>
          <button className="icon-button" type="button" aria-label={t('action.cancel')} onClick={() => setEditing(undefined)}><X size={15} /></button>
          <p id="sidebar-name-help" className={problem || renameError ? 'error-text inline' : 'field-help'} role={problem || renameError ? 'alert' : undefined}>{problem || renameError || t('local.renameHelp')}</p>
        </form>}
    </section>

    <nav className="sidebar-devices" aria-label={t('nav.devices')}>
      <div className="sidebar-heading"><h2>{t('nav.devices')}</h2><button className="icon-button" aria-label={t('action.addDevice')} onClick={() => onAdd()}><Plus size={17} /></button></div>
      {peers.length ? <ul ref={list} className="device-list">{peers.map((peer) => {
        const name = nicknames[peer.id] || peer.name;
        const count = unread(peer.id);
        const presence = presenceOf(available, peer);
        const sendable = canSend(available, peer);
        return <li key={peer.id} className={`device-row ${selectedId === peer.id ? 'selected' : ''}`} onContextMenu={contextMenu(() => [
          { label: t('action.open'), action: () => onSelect({ kind: 'device', id: peer.id }) },
          'separator',
          { label: t('action.sendFiles'), action: () => onSendFiles(peer), enabled: canQueue(available, peer) && !filesBusy },
          { label: t('action.sendClipboard'), action: () => onSendClipboard(peer), enabled: sendable },
          'separator',
          { label: t('device.settingsNamed', { device: name }), action: () => onSelect({ kind: 'device', id: peer.id, settings: true }) },
        ])}>
          <button className="device-row-main" aria-current={selectedId === peer.id ? 'page' : undefined} aria-label={deviceAccessibleName(peer, available, name, count)} onKeyDown={rove} onClick={() => onSelect({ kind: 'device', id: peer.id })}>
            <span className={`device-icon ${presence}`}><DeviceIcon type={peer.deviceType} platform={peer.platform} size={20} /><StatusDot presence={presence} /></span>
            <span className="device-row-text"><strong>{name}</strong><small>{presence === 'connected' ? t('status.connected') : deviceStatus(available, peer)}</small></span>
            <BatteryStatus peer={peer} available={available} compact />
            {count > 0 && <span className="unread-count" aria-hidden="true">{count}</span>}
          </button>
          <span className="device-row-actions">
            <button className="icon-button" disabled={!canQueue(available, peer) || filesBusy} aria-label={t('action.sendFilesTo', { device: name })} title={t('action.sendFilesTo', { device: name })} onClick={() => onSendFiles(peer)}><FileUp size={15} /></button>
            <button className="icon-button" disabled={!sendable} aria-label={t('action.sendClipboardTo', { device: name })} title={t('action.sendClipboardTo', { device: name })} onClick={() => onSendClipboard(peer)}><ClipboardPaste size={15} /></button>
          </span>
        </li>;
      })}</ul> : <p className="sidebar-empty">{t('devices.noneShort')}</p>}

      <section className="sidebar-groups" aria-labelledby="groups-heading">
        <div className="sidebar-heading"><h2 id="groups-heading">{t('nav.groups')}</h2><button className="icon-button" disabled={!available || peers.length === 0} aria-label={t('group.new')} title={t('group.new')} onClick={() => setCreating('')}><Plus size={17} /></button></div>
        {creating !== undefined && <form className="this-device-edit" onSubmit={(event) => { event.preventDefault(); void createGroup(); }}>
          <input aria-label={t('group.nameField')} value={creating} autoFocus maxLength={80} aria-invalid={Boolean(groupProblem) || undefined} onChange={(event) => setCreating(event.target.value)} onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); setCreating(undefined); } }} />
          <button className="icon-button" type="submit" aria-label={t('group.create')} disabled={!creating.trim() || Boolean(groupProblem)}><Check size={15} /></button>
          <button className="icon-button" type="button" aria-label={t('action.cancel')} onClick={() => setCreating(undefined)}><X size={15} /></button>
          {groupProblem && <p className="error-text inline" role="alert">{groupProblem}</p>}
        </form>}
        {groups.length > 0 && <ul className="device-list">{groups.map((group) => {
          const current = view.kind === 'group' && view.id === group.id;
          return <li key={group.id} className={`device-row ${current ? 'selected' : ''}`} onContextMenu={contextMenu(() => [{ label: t('action.open'), action: () => onSelect({ kind: 'group', id: group.id }) }])}>
            <button className="device-row-main" aria-current={current ? 'page' : undefined} onClick={() => onSelect({ kind: 'group', id: group.id })}>
              <span className="device-icon"><Users size={19} /></span>
              <span className="device-row-text"><strong>{group.name}</strong><small>{t('group.memberCount', { count: group.members.length })}</small></span>
            </button>
          </li>;
        })}</ul>}
      </section>

      {nearby.length > 0 && <section className="sidebar-nearby" aria-labelledby="nearby-heading"><div className="sidebar-heading"><h2 id="nearby-heading">{t('nearby.title')}</h2><span className="scanning-label">{data?.discoveryRunning ? t('nearby.looking') : t('nearby.unavailable')}</span></div>
        <ul className="device-list">{nearby.map((peer) => <li key={peer.id} className="device-row nearby" onContextMenu={contextMenu(() => [
          { label: t('action.add'), action: () => onAdd(peer), enabled: available },
          { label: t('guest.sendNamed', { device: peer.name }), action: () => void service.selectFileAsGuest(peer.address).catch(() => undefined), enabled: available && Boolean(peer.address) },
        ])}><span className="device-icon"><DeviceIcon type={peer.deviceType} platform={peer.platform} size={19} /></span><span className="device-row-text"><strong>{peer.name}</strong><small>{deviceTypeLabel(peer.deviceType, peer.platform)}</small></span><button className="button small secondary" disabled={!available} aria-label={t('nearby.addNamed', { device: peer.name, type: deviceTypeLabel(peer.deviceType, peer.platform) })} onClick={() => onAdd(peer)}>{t('action.add')}</button><button className="icon-button" disabled={!available || !peer.address} aria-label={t('guest.sendNamed', { device: peer.name })} title={t('guest.sendNamed', { device: peer.name })} onClick={() => void service.selectFileAsGuest(peer.address).catch(() => undefined)}><FileUp size={15} /></button></li>)}</ul>
      </section>}
    </nav>

    <nav className="sidebar-bottom" aria-label={t('nav.app')}>
      <button className={`nav-item ${view.kind === 'activity' ? 'active' : ''}`} aria-current={view.kind === 'activity' ? 'page' : undefined} onClick={() => onSelect({ kind: 'activity' })}><History size={18} />{t('nav.activity')}</button>
      <button className={`nav-item ${view.kind === 'settings' ? 'active' : ''}`} aria-current={view.kind === 'settings' ? 'page' : undefined} onClick={() => onSelect({ kind: 'settings' })}><Settings2 size={18} />{t('nav.settings')}</button>
      <button className="nav-item" onClick={onHelp}><HelpCircle size={18} />{t('nav.help')}</button>
    </nav>
  </aside>;
}
