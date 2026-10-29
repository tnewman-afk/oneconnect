import { useState } from 'react';
import { ArrowLeft, Check, LoaderCircle, Pencil, Trash2, Users, X } from 'lucide-react';
import Composer from './Composer';
import { friendlyError, nameProblem } from './model';
import type { DeviceGroup, GroupSend, Snapshot } from './model';
import type { ServiceState } from './use-service';
import * as service from './service';
import { t } from './i18n';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;
interface Props {
  group: DeviceGroup;
  data: Snapshot;
  available: boolean;
  service: Service;
  nicknames: Record<string, string>;
  onBack?: () => void;
  onDeleted: () => void;
  onPaste: () => Promise<string>;
  onToast: (text: string) => void;
}

/** "Sent to 2 devices." plus which devices couldn't take it. */
export function groupSummary(results: GroupSend[]): string {
  const sent = results.filter((r) => r.id && !r.error).length;
  const failed = results.filter((r) => r.error);
  const parts = [t('group.sent', { count: sent })];
  if (failed.length) parts.push(t('group.someFailed', { count: failed.length, error: failed[0].error ?? '' }));
  return parts.join(' ');
}

/**
 * One of this PC's groups: which paired devices belong, and a composer that
 * sends to all of them. Groups stay on this PC.
 */
export default function GroupPage({ group, data, available, service: state, nicknames, onBack, onDeleted, onPaste, onToast }: Props) {
  const [editing, setEditing] = useState<string>();
  const [confirming, setConfirming] = useState(false);
  const [picking, setPicking] = useState(false);
  const paired = data.peers.filter((peer) => peer.paired);
  const members = new Set(group.members);
  const anyOnline = paired.some((peer) => members.has(peer.id) && peer.online);
  const sendKey = `group-send:${group.id}`;
  const editKey = `group-edit:${group.id}`;
  const problem = editing !== undefined ? nameProblem(editing) : '';
  async function rename() {
    if (editing === undefined || problem) return;
    if (editing.trim() === group.name) { setEditing(undefined); return; }
    if ((await state.run({ action: 'rename_group', groupId: group.id, name: editing.trim() }, editKey))?.ok) setEditing(undefined);
  }
  function toggle(peerId: string, on: boolean) {
    const next = on ? [...group.members, peerId] : group.members.filter((id) => id !== peerId);
    void state.run({ action: 'set_group_members', groupId: group.id, members: next }, editKey);
  }
  async function sendFiles() {
    setPicking(true);
    try {
      const results = await service.selectFilesForGroup(group.id);
      if (results.length) onToast(groupSummary(results.flat()));
    } catch (failure) { onToast(friendlyError(failure)); }
    finally { setPicking(false); }
  }
  return <div className="device-page group-page">
    <header className="device-header">
      {onBack && <button className="icon-button back-button" onClick={onBack} aria-label={t('action.backToDevices')}><ArrowLeft size={20} /></button>}
      <span className="device-icon large"><Users size={26} /></span>
      <div className="device-heading">
        {editing === undefined ? <h1>{group.name}</h1>
          : <form className="this-device-edit" onSubmit={(event) => { event.preventDefault(); void rename(); }}>
            <input aria-label={t('group.nameField')} value={editing} autoFocus maxLength={80} aria-invalid={Boolean(problem) || undefined} onChange={(event) => setEditing(event.target.value)} onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); setEditing(undefined); } }} />
            <button className="icon-button" type="submit" aria-label={t('action.save')} disabled={Boolean(problem) || state.pending(editKey)}><Check size={15} /></button>
            <button className="icon-button" type="button" aria-label={t('action.cancel')} onClick={() => setEditing(undefined)}><X size={15} /></button>
            {problem && <p className="error-text inline" role="alert">{problem}</p>}
          </form>}
        <p className="device-status-line"><span>{t('group.memberCount', { count: group.members.length })}</span></p>
      </div>
      {editing === undefined && <button className="icon-button" disabled={!available} onClick={() => setEditing(group.name)} aria-label={t('group.rename', { group: group.name })}><Pencil size={18} /></button>}
      <button className="icon-button" disabled={!available} onClick={() => setConfirming(true)} aria-label={t('group.delete')}><Trash2 size={18} /></button>
    </header>
    {confirming && <div className="request-banner" role="alert"><Trash2 size={20} aria-hidden="true" /><div><strong>{t('group.deleteConfirm', { group: group.name })}</strong></div>
      <button className="button small secondary" onClick={() => setConfirming(false)}>{t('action.cancel')}</button>
      <button className="button small primary" onClick={() => void state.run({ action: 'delete_group', groupId: group.id }, editKey).then((response) => { if (response?.ok) onDeleted(); })}>{t('group.delete')}</button></div>}
    {state.errorFor(editKey) && <p className="error-text" role="alert">{state.errorFor(editKey)}</p>}

    <fieldset className="setup-grants group-members"><legend>{t('group.members', { group: group.name })}</legend>
      {paired.map((peer) => <label key={peer.id} className="check-row"><input type="checkbox" checked={members.has(peer.id)} disabled={!available || state.pending(editKey)} onChange={(event) => toggle(peer.id, event.target.checked)} /><span>{nicknames[peer.id] || peer.name}</span></label>)}
      {group.members.length === 0 && <p className="small-muted">{t('group.noMembers')}</p>}
    </fieldset>

    <Composer peer={{ id: `group-${group.id}`, name: group.name }} canSend={available && group.members.length > 0} online={anyOnline} sending={state.pending(sendKey)} error={state.errorFor(sendKey)} filesBusy={picking}
      onFiles={() => void sendFiles()} onPaste={onPaste}
      onSend={async (text, kind) => {
        const response = await state.run({ action: 'send_text_to_group', groupId: group.id, text, kind }, sendKey);
        if (!response?.ok) return false;
        const results: GroupSend[] = response.result ? JSON.parse(response.result) : [];
        onToast(groupSummary(results));
        return true;
      }} />
    {picking && <p className="small-muted" role="status"><LoaderCircle size={14} className="spin" /> {t('group.sendFiles', { group: group.name })}</p>}
    <p className="small-muted">{t('group.offlineLater')}</p>
  </div>;
}
