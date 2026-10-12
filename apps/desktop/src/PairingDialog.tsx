import { useEffect, useState } from 'react';
import { ArrowRight, Check, Fingerprint, Globe2, Radio, ShieldCheck } from 'lucide-react';
import { Modal, PlatformIcon } from './components';
import { canApprovePairing } from './model';
import type { Action, PairingRequest, ServiceResponse, Snapshot } from './model';

interface Props {
  data?: Snapshot;
  available: boolean;
  busy: boolean;
  error: string;
  initialRequestId?: string;
  run: (action: Action) => Promise<ServiceResponse | undefined>;
  onClose: () => void;
}
export default function PairingDialog({ data, available, busy, error, initialRequestId, run, onClose }: Props) {
  const [address, setAddress] = useState('');
  const [requestId, setRequestId] = useState(initialRequestId);
  const [comparedId, setComparedId] = useState<string>();
  const [sent, setSent] = useState(false);
  const [approvedPeerId, setApprovedPeerId] = useState<string>();
  const request: PairingRequest | undefined = data?.pairingRequests.find((item) => item.id === requestId) ?? data?.pairingRequests[0];
  const pairingComplete = Boolean(approvedPeerId && data?.peers.some((peer) => peer.id === approvedPeerId && peer.paired));
  useEffect(() => { if (pairingComplete) onClose(); }, [pairingComplete, onClose]);
  // Discovery finds endpoints before an authenticated connection exists.
  const peers = data?.peers.filter((peer) => !peer.paired) ?? [];
  async function connect(endpoint: string) {
    const response = await run({ action: 'connect', address: endpoint.trim() });
    if (response) { setSent(true); setRequestId(response.snapshot?.pairingRequests[0]?.id); setComparedId(undefined); }
  }
  return <Modal title={request ? 'Make it official.' : 'Bring your devices together.'} subtitle={request ? `Verify the connection with ${request.peerName}.` : 'Open OneConnect on both devices to get started.'} onClose={onClose}>
    {request ? <div className="verify-content"><div className="fingerprint-art"><Fingerprint size={38} /></div><span className="eyebrow">CHECK BOTH SCREENS</span><div className="verification-code" aria-label={`Verification code ${request.verificationCode}`}>{request.verificationCode}</div><p>The code on <strong>{request.peerName}</strong> must match this one. Approve on both devices to pair.</p>
      {request.approvedLocally ? <div className="waiting-label"><Radio size={18} /> Waiting for the other device to approve</div> : <label className="check-label"><input type="checkbox" checked={comparedId === request.id} onChange={(event) => setComparedId(event.target.checked ? request.id : undefined)} /> <span>I checked. The codes match.</span></label>}
      <div className="modal-actions"><button className="button secondary" disabled={busy} onClick={() => void run({ action: 'reject_pairing', requestId: request.id }).then((result) => { if (result) onClose(); })}>Reject</button><button className="button primary" disabled={busy || !canApprovePairing(available, request, comparedId === request.id)} onClick={() => void run({ action: 'approve_pairing', requestId: request.id }).then((result) => { if (result) { setComparedId(undefined); setApprovedPeerId(request.peerId); } })}><ShieldCheck size={17} />{request.approvedLocally ? 'Approved here' : 'Pair devices'}</button></div>
    </div> : <><div className="pairing-visual"><div className="pair-ring" /><div className="pair-ring second" /><span className="pair-icon"><Radio size={30} /></span></div>
      {!available && <div className="inline-notice">{data ? 'The connection service is unavailable. Close this window and use Retry to reconnect.' : 'Open the native desktop app to discover and pair devices.'}</div>}
      <div className="section-label"><span>NEARBY DEVICES</span><span className="scanning-label"><span className={`status-dot ${available ? 'online' : ''}`} />{available ? 'Looking nearby' : 'Desktop app required'}</span></div>
      <div className="nearby-list">{peers.length ? peers.map((peer) => <button key={peer.id} className="nearby-device" aria-label={`Connect to ${peer.name}, ${peer.platform}`} disabled={busy || !available} onClick={() => void connect(peer.address)}><span className="device-icon"><PlatformIcon platform={peer.platform} /></span><span><strong>{peer.name}</strong><small>{peer.platform}</small></span><ArrowRight size={18} /></button>) : <p>Nothing nearby yet. Keep both devices on the same network, or connect by address below.</p>}</div>
      <form className="address-form" onSubmit={(event) => { event.preventDefault(); void connect(address); }}><label htmlFor="peer-address">Connect by address</label><div className="input-with-button"><Globe2 size={18} /><input id="peer-address" placeholder="192.168.1.20:53317" autoComplete="off" value={address} onChange={(event) => setAddress(event.target.value)} disabled={!available} /><button type="submit" aria-label="Connect to address" disabled={!available || busy || !address.trim()}><ArrowRight size={20} /></button></div><small>Use the address shown in Settings on your other device. A Tailscale address works too.</small></form>
      {sent && <div className="waiting-label"><Check size={17} /> Connection requested. Waiting for a verification code.</div>}
      <div className="privacy-note"><ShieldCheck size={17} /><span>No account. You decide which devices you trust.</span></div>
    </>}{error && <p className="error-text" role="alert">{error}</p>}
  </Modal>;
}
