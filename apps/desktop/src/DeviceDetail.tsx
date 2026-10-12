import { useState } from 'react';
import { ArrowRight, Clipboard, FileUp, Link2, Send, ShieldCheck, Unplug } from 'lucide-react';
import { Modal, PlatformIcon } from './components';
import { canSend, shareableText } from './model';
import type { Action, Peer, ServiceResponse } from './model';
import * as service from './service';

interface Props { peer: Peer; available: boolean; busy: boolean; error: string; run: (action: Action | (() => Promise<ServiceResponse>)) => Promise<ServiceResponse | undefined>; onClose: () => void; onClipboard: () => void }
export default function DeviceDetail({ peer, available, busy, error, run, onClose, onClipboard }: Props) {
  const [text, setText] = useState('');
  const [kind, setKind] = useState<'text' | 'link'>('text');
  const [revoke, setRevoke] = useState(false);
  const sendAllowed = canSend(available, peer) && !busy;
  const online = available && peer.online;
  return <Modal title={peer.name} subtitle={`${peer.platform} · ${online ? 'Online now' : 'Offline'}`} onClose={onClose}>
    <div className="device-detail-art"><PlatformIcon platform={peer.platform} size={58} /><span className={`status-dot ${online ? 'online' : ''}`} /></div>
    <div className="trust-line"><ShieldCheck size={17} /><span>Paired & verified</span></div>
    {!online && <div className="inline-notice">Open OneConnect on this device and check its network connection to send again.</div>}
    <div className="device-actions"><button className="action-tile" disabled={!sendAllowed} onClick={() => void run(() => service.pickAndSend(peer.id))}><FileUp size={23} /><span>Send a file</span><ArrowRight size={16} /></button><button className="action-tile" disabled={!sendAllowed} onClick={onClipboard}><Clipboard size={23} /><span>Send clipboard</span><ArrowRight size={16} /></button></div>
    <form className="send-text-form" onSubmit={(event) => { event.preventDefault(); void run({ action: 'send_text', peerId: peer.id, text: text.trim(), kind }).then((response) => { if (response) setText(''); }); }}><div className="section-label"><label htmlFor="share-text">SEND SOMETHING</label><div className="mini-tabs"><button type="button" className={kind === 'text' ? 'active' : ''} aria-pressed={kind === 'text'} onClick={() => setKind('text')}><Send size={13} />Text</button><button type="button" className={kind === 'link' ? 'active' : ''} aria-pressed={kind === 'link'} onClick={() => setKind('link')}><Link2 size={13} />Link</button></div></div><textarea id="share-text" placeholder={kind === 'link' ? 'https://…' : 'A note, an idea, anything.'} value={text} maxLength={32768} onChange={(event) => setText(event.target.value)} disabled={!sendAllowed} /><button className="button primary" type="submit" disabled={!sendAllowed || !shareableText(text)}><Send size={16} />Send {kind === 'link' ? 'link' : 'text'}</button></form>
    <div className="device-address"><span>Address</span><code>{peer.address}</code></div>
    {revoke ? <div className="revoke-confirm"><p>Remove this trusted device? You’ll need to pair again to reconnect.</p><div><button className="button secondary" onClick={() => setRevoke(false)}>Keep device</button><button className="button danger" disabled={busy} onClick={() => void run({ action: 'unpair', peerId: peer.id }).then((response) => { if (response) onClose(); })}>Remove device</button></div></div> : <button className="text-button danger-text" disabled={!available || busy} onClick={() => setRevoke(true)}><Unplug size={15} />Remove trusted device</button>}
    {error && <p className="error-text" role="alert">{error}</p>}
  </Modal>;
}
