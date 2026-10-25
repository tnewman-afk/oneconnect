import { useId, useState } from 'react';
import { ArrowRight, Battery, Check, Clipboard, FileUp, Link2, Send, ShieldCheck, Unplug } from 'lucide-react';
import { Modal, PlatformIcon } from './components';
import BatteryStatus from './BatteryStatus';
import { canSend, shareableText } from './model';
import type { Action, LocalBattery, Peer, ServiceResponse } from './model';

interface Props { peer: Peer; localBattery?: LocalBattery | null; available: boolean; busy: boolean; error: string; run: (action: Action | (() => Promise<ServiceResponse>)) => Promise<ServiceResponse | undefined>; onClose: () => void; onClipboard: () => void; onFiles?: (peer: Peer) => void; filesBusy?: boolean }

function SharingSwitch({ label, description, allowed, disabled, onChange }: { label: string; description: string; allowed: boolean; disabled: boolean; onChange: () => void }) {
  const descriptionId = useId();
  return <div className="sharing-control"><div><strong>{label}</strong><p id={descriptionId}>{description}</p></div><button className="sharing-switch" type="button" role="switch" aria-label={label} aria-describedby={descriptionId} aria-checked={allowed} disabled={disabled} onClick={onChange}><span className="switch-thumb"><Check size={12} /></span></button></div>;
}

export default function DeviceDetail({ peer, localBattery, available, busy, error, run, onClose, onClipboard, onFiles, filesBusy = false }: Props) {
  const [text, setText] = useState('');
  const [kind, setKind] = useState<'text' | 'link'>('text');
  const [revoke, setRevoke] = useState(false);
  const sendAllowed = canSend(available, peer) && !busy;
  const online = available && peer.online;
  const permissionsEditable = available && peer.paired && !busy;
  const shareBattery = peer.permissions?.shareBattery === true;
  return <Modal title={peer.name} subtitle={`${peer.platform} · ${online ? 'Online now' : 'Offline'}`} onClose={onClose}>
    <div className="device-detail-art"><PlatformIcon platform={peer.platform} size={58} /><span className={`status-dot ${online ? 'online' : ''}`} /></div>
    <BatteryStatus peer={peer} available={available} detail />
    <div className="trust-line"><ShieldCheck size={17} /><span>Paired & verified</span></div>
    {!online && <div className="inline-notice">Open OneConnect on this device and check its network connection to send again.</div>}
    <section className="incoming-sharing" aria-label="Incoming sharing"><div className="incoming-sharing-heading"><ShieldCheck size={17} /><h3>Allow from this device</h3></div>{peer.permissions ? <><SharingSwitch label="Files and photos" description="Receive files, including photos." allowed={peer.permissions.receiveFiles} disabled={!permissionsEditable} onChange={() => void run({ action: 'set_permission', peerId: peer.id, permission: 'files', value: peer.permissions.receiveFiles ? 'block' : 'allow' })} /><SharingSwitch label="Text and links" description="Receive text, links and clipboard shares." allowed={peer.permissions.receiveText} disabled={!permissionsEditable} onChange={() => void run({ action: 'set_permission', peerId: peer.id, permission: 'text', value: peer.permissions.receiveText ? 'block' : 'allow' })} /><p className="sharing-note">Blocking stops incoming shares. Things already received stay here, and you can still send.</p></> : <p className="sharing-note">Update OneConnect to manage incoming sharing.</p>}</section>
    <section className="incoming-sharing" aria-label="Outgoing sharing"><div className="incoming-sharing-heading"><Battery size={17} /><h3>Share from this device</h3></div><SharingSwitch label="Battery level" description="Let this device see this computer’s battery level." allowed={shareBattery} disabled={!permissionsEditable} onChange={() => void run({ action: 'set_permission', peerId: peer.id, permission: 'battery', value: shareBattery ? 'block' : 'allow' })} /><p className="sharing-note">{localBattery === null ? 'This computer isn’t reporting a battery. Sharing starts when one is available.' : 'Your battery level is shared only when you turn this on.'}</p></section>
    <section className="incoming-sharing" aria-label="Device tools"><h3>Device tools</h3>
      <SharingSwitch label="Synced clipboard" description="Sync copied text. Enable on both devices; Android sends while OneConnect is open." allowed={peer.permissions?.syncClipboard === true} disabled={!permissionsEditable} onChange={() => void run({ action: 'set_permission', peerId: peer.id, permission: 'clipboard', value: peer.permissions?.syncClipboard ? 'block' : 'allow' })} />
      <SharingSwitch label="Share my library" description="Allow this device to browse and download files added to Files or Photos." allowed={peer.permissions?.shareLibrary === true} disabled={!permissionsEditable} onChange={() => void run({ action: 'set_permission', peerId: peer.id, permission: 'library', value: peer.permissions?.shareLibrary ? 'block' : 'allow' })} />
      <SharingSwitch label="Media controls" description="Show this PC's current media and allow playback controls from this device." allowed={peer.permissions?.shareMedia === true} disabled={!permissionsEditable} onChange={() => void run({ action: 'set_permission', peerId: peer.id, permission: 'media', value: peer.permissions?.shareMedia ? 'block' : 'allow' })} />
    </section>
    <div className="device-actions"><button className="action-tile" disabled={!sendAllowed || filesBusy} onClick={() => onFiles?.(peer)}><FileUp size={23} /><span>Send files</span><ArrowRight size={16} /></button><button className="action-tile" disabled={!sendAllowed} onClick={onClipboard}><Clipboard size={23} /><span>Send clipboard</span><ArrowRight size={16} /></button></div>
    <form className="send-text-form" onSubmit={(event) => { event.preventDefault(); void run({ action: 'send_text', peerId: peer.id, text: text.trim(), kind }).then((response) => { if (response) setText(''); }); }}><div className="section-label"><label htmlFor="share-text">MESSAGE</label><div className="mini-tabs"><button type="button" className={kind === 'text' ? 'active' : ''} aria-pressed={kind === 'text'} onClick={() => setKind('text')}><Send size={13} />Text</button><button type="button" className={kind === 'link' ? 'active' : ''} aria-pressed={kind === 'link'} onClick={() => setKind('link')}><Link2 size={13} />Link</button></div></div><textarea id="share-text" placeholder={kind === 'link' ? 'https://…' : 'Write a message.'} value={text} maxLength={32768} onChange={(event) => setText(event.target.value)} disabled={!sendAllowed} /><button className="button primary" type="submit" disabled={!sendAllowed || !shareableText(text)}><Send size={16} />Send {kind === 'link' ? 'link' : 'text'}</button></form>
    <div className="device-address"><span>Address</span><code>{peer.address}</code></div>
    {revoke ? <div className="revoke-confirm"><p>Remove this trusted device? You’ll need to pair again to reconnect.</p><div><button className="button secondary" onClick={() => setRevoke(false)}>Keep device</button><button className="button danger" disabled={busy} onClick={() => void run({ action: 'unpair', peerId: peer.id }).then((response) => { if (response) onClose(); })}>Remove device</button></div></div> : <button className="text-button danger-text" disabled={!available || busy} onClick={() => setRevoke(true)}><Unplug size={15} />Remove trusted device</button>}
    {error && <p className="error-text" role="alert">{error}</p>}
  </Modal>;
}
