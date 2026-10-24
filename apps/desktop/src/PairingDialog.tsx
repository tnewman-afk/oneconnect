import { useEffect, useRef, useState } from 'react';
import { ArrowRight, Fingerprint, Globe2, LoaderCircle, QrCode, Radio, ShieldCheck } from 'lucide-react';
import PairingCodeCard from './PairingCodeCard';
import { usePairingCode } from './use-pairing-code';
import { Modal, PlatformIcon } from './components';
import { canApprovePairing } from './model';
import type { Action, ConnectReceipt, PairingRequest, ServiceResponse, Snapshot } from './model';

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
  const [receipt, setReceipt] = useState<ConnectReceipt>();
  const [comparedId, setComparedId] = useState<string>();
  const [connecting, setConnecting] = useState(false);
  const [problem, setProblem] = useState('');
  const [approvedPeerId, setApprovedPeerId] = useState<string>();
  const [showCode, setShowCode] = useState(false);
  const pairingCode = usePairingCode(showCode && available);
  const attempt = useRef(0);
  const request: PairingRequest | undefined = data?.pairingRequests.find((item) => item.id === requestId && (!receipt || item.peerId === receipt.peerId));
  const completedPeer = receipt?.peerId ?? approvedPeerId;
  const pairingComplete = Boolean(available && !request && completedPeer && data?.peers.some((peer) => peer.id === completedPeer && peer.paired));
  const ended = Boolean(requestId && data && !request && !pairingComplete);
  const blocked = busy || connecting;
  const discovery = available && data?.discoveryRunning;
  const peers = data?.peers.filter((peer) => !peer.paired) ?? [];

  useEffect(() => { if (pairingComplete) { attempt.current += 1; onClose(); } }, [pairingComplete, onClose]);
  useEffect(() => {
    if (!available) { attempt.current += 1; setConnecting(false); }
  }, [available]);
  useEffect(() => () => { attempt.current += 1; }, []);
  useEffect(() => {
    const matched = data?.invitationMatch;
    if (!showCode || !pairingCode.code || !matched || matched.invitationId !== pairingCode.code.id) return;
    if (!matched.active) { setRequestId(matched.sessionId); return; }
    const selected = data.pairingRequests.find(item => item.id === matched.sessionId && item.peerId === matched.peerId);
    if (selected && requestId !== selected.id) { setRequestId(selected.id); setComparedId(undefined); }
    else if (data.peers.some(peer => peer.id === matched.peerId && peer.paired && peer.online)) onClose();
  }, [showCode, pairingCode.code, data, onClose, requestId]);

  async function connect(endpoint: string) {
    if (blocked || !available) return;
    const current = ++attempt.current;
    setProblem('');
    setConnecting(true);
    const response = await run({ action: 'connect', address: endpoint.trim() });
    if (current !== attempt.current) return;
    setConnecting(false);
    if (!response?.ok) return;
    const connected = response.connection;
    if (!connected || (!connected.paired && !connected.pairingRequestId)) {
      setProblem('Couldn’t confirm which device connected. Close this window and try again.');
      return;
    }
    if (connected.paired) { onClose(); return; }
    setReceipt(connected);
    setRequestId(connected.pairingRequestId ?? undefined);
    setComparedId(undefined);
  }

  function startAgain() {
    setShowCode(false);
    attempt.current += 1;
    setRequestId(undefined);
    setReceipt(undefined);
    setComparedId(undefined);
    setApprovedPeerId(undefined);
    setProblem('');
  }

  function close() { attempt.current += 1; onClose(); }

  async function reject(selected: PairingRequest) {
    const current = attempt.current;
    const result = await run({ action: 'reject_pairing', requestId: selected.id });
    if (current === attempt.current && result?.ok) close();
  }

  async function approve(selected: PairingRequest) {
    const current = attempt.current;
    const result = await run({ action: 'approve_pairing', requestId: selected.id });
    if (current === attempt.current && result?.ok) {
      setComparedId(undefined);
      setApprovedPeerId(selected.peerId);
    }
  }

  return <Modal title={request ? 'Make it official.' : connecting ? 'Finding your other screen.' : ended ? 'This connection ended.' : 'Bring your devices together.'} subtitle={request ? `Verify the connection with ${request.peerName}.` : connecting ? 'Keep OneConnect open on both devices.' : ended ? 'Try again when both devices are ready.' : 'Open OneConnect on both devices to get started.'} onClose={close}>
    {request ? <div className="verify-content"><div className="fingerprint-art"><Fingerprint size={38} /></div><span className="eyebrow">CHECK BOTH SCREENS</span><div className="verification-code" aria-label={`Verification code ${request.verificationCode}`}>{request.verificationCode}</div><p>The code on <strong>{request.peerName}</strong> must match this one. Approve on both devices to pair.</p>
      {request.approvedLocally ? <div className="waiting-label"><Radio size={18} /> Waiting for the other device to approve</div> : <label className="check-label"><input type="checkbox" checked={comparedId === request.id} onChange={(event) => setComparedId(event.target.checked ? request.id : undefined)} /> <span>I checked. The codes match.</span></label>}
      <div className="modal-actions"><button className="button secondary" disabled={blocked || !available} onClick={() => void reject(request)}>Reject</button><button className="button primary" disabled={blocked || !canApprovePairing(available, request, comparedId === request.id)} onClick={() => void approve(request)}><ShieldCheck size={17} />{request.approvedLocally ? 'Approved here' : 'Pair devices'}</button></div>
    </div> : connecting ? <div className="pair-connection-state" role="status"><div className="fingerprint-art"><LoaderCircle size={35} className="spin" /></div><p>Connecting to your device…</p><small>Your verification code appears after both devices connect.</small></div> : ended ? <div className="pair-connection-state"><div className="fingerprint-art"><Radio size={35} /></div><p>The device disconnected or this request is no longer available.</p><button className="button primary" disabled={blocked || !available} onClick={startAgain}>Try another connection <ArrowRight size={17} /></button></div> : <>
      <div className="pair-methods"><button className={`button small ${showCode ? 'primary' : 'secondary'}`} disabled={blocked || !available} aria-pressed={showCode} onClick={() => setShowCode(true)}><QrCode size={17} />Show a pairing code</button><button className={`button small ${showCode ? 'secondary' : 'primary'}`} disabled={blocked} aria-pressed={!showCode} onClick={() => setShowCode(false)}>Nearby & address</button></div>
      {showCode ? available ? <PairingCodeCard {...pairingCode} onRenew={() => void pairingCode.renew()} /> : <div className="inline-notice">The connection service is unavailable. Reconnect to create a new pairing code.</div> : <>
      <div className="pairing-visual"><div className="pair-ring" /><div className="pair-ring second" /><span className="pair-icon"><Radio size={30} /></span></div>
      {!available && <div className="inline-notice">{data ? 'The connection service is unavailable. Close this window and use Retry to reconnect.' : 'Open the native desktop app to discover and pair devices.'}</div>}
      {Boolean(data?.pairingRequests.length) && <div className="nearby-list"><div className="section-label"><span>PAIRING REQUESTS</span></div>{data?.pairingRequests.map((incoming) => <button key={incoming.id} className="nearby-device" aria-label={`Review request from ${incoming.peerName}`} disabled={blocked || !available} onClick={() => { setRequestId(incoming.id); setComparedId(undefined); }}><ShieldCheck size={21} /><span><strong>{incoming.peerName}</strong><small>Compare the code before pairing</small></span><ArrowRight size={18} /></button>)}</div>}
      <div className="section-label"><span>NEARBY DEVICES</span><span className="scanning-label"><span className={`status-dot ${discovery ? 'online' : ''}`} />{discovery ? 'Looking nearby' : available ? 'Discovery unavailable' : 'Desktop app required'}</span></div>
      <div className="nearby-list">{peers.length ? peers.map((peer) => <button key={peer.id} className="nearby-device" aria-label={`Connect to ${peer.name}, ${peer.platform}`} disabled={blocked || !available} onClick={() => void connect(peer.address)}><span className="device-icon"><PlatformIcon platform={peer.platform} /></span><span><strong>{peer.name}</strong><small>{peer.platform}</small></span><ArrowRight size={18} /></button>) : <p>Nothing nearby yet. Keep both devices on the same network, or connect by address below.</p>}</div>
      <form className="address-form" onSubmit={(event) => { event.preventDefault(); void connect(address); }}><label htmlFor="peer-address">Connect by address</label><div className="input-with-button"><Globe2 size={18} /><input id="peer-address" placeholder="192.168.1.20:53317" autoComplete="off" value={address} onChange={(event) => setAddress(event.target.value)} disabled={!available || connecting} /><button type="submit" aria-label="Connect to address" disabled={!available || blocked || !address.trim()}><ArrowRight size={20} /></button></div><small>Use the address shown in Settings on your other device. A Tailscale address works too.</small></form>
      <div className="privacy-note"><ShieldCheck size={17} /><span>No account. You decide which devices you trust.</span></div>
      </>}
    </>}{(problem || error) && <p className="error-text" role="alert">{problem || error}</p>}
  </Modal>;
}
