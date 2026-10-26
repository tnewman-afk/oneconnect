import { useState } from 'react';
import { ArrowRight, Clipboard, Copy, FileUp, Link2, LoaderCircle, Send, Unplug } from 'lucide-react';
import { DeviceIcon, Modal, PermissionSwitch, deviceTypeLabel } from './components';
import BatteryStatus from './BatteryStatus';
import { canSend, deviceStatus, isLink, shareableText } from './model';
import type { Action, LocalBattery, Peer, PeerPermissions } from './model';
import { actionKey } from './use-service';
import type { ServiceState } from './use-service';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;
interface Props { peer: Peer; localBattery?: LocalBattery | null; available: boolean; service: Service; onClose: () => void; onClipboard: (peer: Peer) => void; clipboardPending?: boolean; clipboardError?: string; onFiles?: (peer: Peer) => void; filesBusy?: boolean; filesError?: string; onCopy?: (text: string) => void }
type Grant = { permission: Extract<Action, { action: 'set_permission' }>['permission']; field: keyof PeerPermissions; label: string; description?: string };

/** Sentences with a subject, all about what this device may do here. */
function grants(peer: Peer, localBattery?: LocalBattery | null): Grant[] {
  return [
    { permission: 'files', field: 'receiveFiles', label: 'Send you files', description: 'Files and photos are saved to your received files folder.' },
    { permission: 'text', field: 'receiveText', label: 'Send you text and links' },
    { permission: 'battery', field: 'shareBattery', label: 'See your battery', description: localBattery === null ? 'This PC isn’t reporting a battery. Sharing starts when one is available.' : undefined },
    { permission: 'clipboard', field: 'syncClipboard', label: 'Use your clipboard', description: `Copies sync both ways when ${peer.name} turns this on too.` },
    { permission: 'library', field: 'shareLibrary', label: 'Browse your shared files', description: 'Only files you add under Shared files.' },
    { permission: 'media', field: 'shareMedia', label: 'Control your media', description: 'See what’s playing on this PC and play, pause or skip.' },
  ];
}

export default function DeviceDetail({ peer, localBattery, available, service, onClose, onClipboard, clipboardPending = false, clipboardError = '', onFiles, filesBusy = false, filesError = '', onCopy }: Props) {
  const [text, setText] = useState('');
  const [forget, setForget] = useState(false);
  const sendAllowed = canSend(available, peer);
  const permissionsEditable = available && peer.paired;
  const link = isLink(text);
  const kind = link ? 'link' : 'text';
  const textKey = actionKey({ action: 'send_text', peerId: peer.id, text: '', kind });
  const textPending = service.pending(textKey);
  const forgetKey = actionKey({ action: 'unpair', peerId: peer.id });
  return <Modal title={peer.name} subtitle={`${deviceTypeLabel(peer.deviceType, peer.platform)} · ${deviceStatus(available, peer)}`} onClose={onClose}>
    <div className="device-detail-art"><DeviceIcon type={peer.deviceType} platform={peer.platform} size={58} /><span className={`status-dot ${available && peer.online ? 'online' : ''}`} /></div>
    <BatteryStatus peer={peer} available={available} detail />
    {!(available && peer.online) && <div className="inline-notice">{peer.name} is offline. Open OneConnect on {peer.name} and make sure both devices are on the same network.</div>}
    <div className="device-actions"><button className="action-tile" disabled={!sendAllowed || filesBusy} onClick={() => onFiles?.(peer)}><FileUp size={23} /><span>Send files</span><ArrowRight size={16} /></button><button className="action-tile" disabled={!sendAllowed} aria-busy={clipboardPending || undefined} onClick={() => { if (!clipboardPending) onClipboard(peer); }}>{clipboardPending ? <LoaderCircle size={23} className="spin" /> : <Clipboard size={23} />}<span>Send clipboard</span><ArrowRight size={16} /></button></div>
    {(filesError || clipboardError) && <p className="error-text" role="alert">{filesError || clipboardError}</p>}
    <form className="send-text-form" onSubmit={(event) => { event.preventDefault(); if (textPending) return; void service.run({ action: 'send_text', peerId: peer.id, text: text.trim(), kind }, textKey).then((response) => { if (response) setText(''); }); }}>
      <label className="section-label" htmlFor="share-text">Message or link</label>
      <textarea id="share-text" placeholder={`Write to ${peer.name}, or paste a link`} value={text} maxLength={32768} onChange={(event) => setText(event.target.value)} disabled={!sendAllowed} onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); event.currentTarget.form?.requestSubmit(); } }} />
      <button className="button primary" type="submit" disabled={!sendAllowed || !shareableText(text)} aria-busy={textPending || undefined}>{link ? <Link2 size={16} /> : <Send size={16} />}{link ? 'Send link' : 'Send text'}</button>
      {service.errorFor(textKey) && <p className="error-text" role="alert">{service.errorFor(textKey)}</p>}
    </form>
    <section className="incoming-sharing" aria-label={`${peer.name} can`}><div className="incoming-sharing-heading"><h3>{peer.name} can</h3></div>
      {grants(peer, localBattery).map((grant) => {
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: grant.permission, value: peer.permissions?.[grant.field] ? 'block' : 'allow' };
        const key = actionKey(action);
        return <PermissionSwitch key={grant.permission} label={grant.label} description={grant.description} allowed={peer.permissions?.[grant.field] === true} disabled={!permissionsEditable} pending={service.pending(key)} error={service.errorFor(key)} onChange={() => void service.run(action)} />;
      })}
      <p className="sharing-note">Turning something off stops new items. Items you already received stay in Activity.</p>
    </section>
    <div className="device-address"><span>Address</span><code>{peer.address}</code>{onCopy && peer.address && <button className="icon-button" aria-label={`Copy ${peer.address}`} onClick={() => onCopy(peer.address)}><Copy size={15} /></button>}</div>
    {forget ? <div className="revoke-confirm"><p>Forget {peer.name}? It won’t be able to connect or send you anything until you add it again.</p><div><button className="button secondary" onClick={() => setForget(false)}>Cancel</button><button className="button danger" disabled={!available} aria-busy={service.pending(forgetKey) || undefined} onClick={() => { if (!service.pending(forgetKey)) void service.run({ action: 'unpair', peerId: peer.id }).then((response) => { if (response) onClose(); }); }}>Forget</button></div>{service.errorFor(forgetKey) && <p className="error-text" role="alert">{service.errorFor(forgetKey)}</p>}</div> : <button className="text-button danger-text" disabled={!available} onClick={() => setForget(true)}><Unplug size={15} />Forget device</button>}
  </Modal>;
}
