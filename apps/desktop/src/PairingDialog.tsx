import { useEffect, useRef, useState } from 'react';
import { ArrowRight, ChevronDown, Globe2, LoaderCircle, Radio, ShieldCheck } from 'lucide-react';
import PairingCodeCard from './PairingCodeCard';
import { usePairingCode } from './use-pairing-code';
import { DeviceIcon, Modal, deviceTypeLabel } from './components';
import { canApprovePairing } from './model';
import type { Action, ConnectReceipt, PairingRequest, ServiceResponse, Snapshot } from './model';

interface Props {
  data?: Snapshot;
  available: boolean;
  initialRequestId?: string;
  run: (action: Action, key?: string) => Promise<ServiceResponse | undefined>;
  /** Errors from this flow only. */
  error?: string;
  onClose: () => void;
}
const FLOW = 'add-device';
export default function PairingDialog({ data, available, error = '', initialRequestId, run, onClose }: Props) {
  const [address, setAddress] = useState('');
  const [requestId, setRequestId] = useState(initialRequestId);
  const [receipt, setReceipt] = useState<ConnectReceipt>();
  const [connecting, setConnecting] = useState<string | false>(false);
  const [deciding, setDeciding] = useState(false);
  const [problem, setProblem] = useState('');
  const [approvedPeerId, setApprovedPeerId] = useState<string>();
  const [lastPeerName, setLastPeerName] = useState('');
  const [otherWays, setOtherWays] = useState(false);
  const showCode = available && !requestId && !connecting;
  // The code stays valid while its own pairing request is being checked:
  // revoking it would end that session. It is revoked when the dialog closes.
  const pairingCode = usePairingCode(available);
  const attempt = useRef(0);
  const request: PairingRequest | undefined = data?.pairingRequests.find((item) => item.id === requestId && (!receipt || item.peerId === receipt.peerId));
  const completedPeer = receipt?.peerId ?? approvedPeerId;
  const pairingComplete = Boolean(available && !request && completedPeer && data?.peers.some((peer) => peer.id === completedPeer && peer.paired));
  const ended = Boolean(requestId && data && !request && !pairingComplete);
  const blocked = deciding || Boolean(connecting);
  const discovery = available && data?.discoveryRunning;
  const peers = data?.peers.filter((peer) => !peer.paired) ?? [];
  const otherName = request?.peerName ?? lastPeerName;

  useEffect(() => { if (request) setLastPeerName(request.peerName); }, [request]);
  useEffect(() => { if (pairingComplete) { attempt.current += 1; onClose(); } }, [pairingComplete, onClose]);
  useEffect(() => {
    if (!available) { attempt.current += 1; setConnecting(false); }
  }, [available]);
  useEffect(() => () => { attempt.current += 1; }, []);
  // Codes renew quietly before they expire, so nobody races a countdown.
  const { code, remaining, loading, error: codeError, renew } = pairingCode;
  useEffect(() => { if (showCode && code && remaining === 0 && !loading && !codeError) void renew(); }, [showCode, code, remaining, loading, codeError, renew]);
  useEffect(() => {
    const matched = data?.invitationMatch;
    if (!pairingCode.code || !matched || matched.invitationId !== pairingCode.code.id) return;
    if (!matched.active) { setRequestId(matched.sessionId); return; }
    const selected = data.pairingRequests.find(item => item.id === matched.sessionId && item.peerId === matched.peerId);
    if (selected && requestId !== selected.id) setRequestId(selected.id);
    else if (data.peers.some(peer => peer.id === matched.peerId && peer.paired && peer.online)) onClose();
  }, [pairingCode.code, data, onClose, requestId]);

  async function connect(endpoint: string, name = '') {
    if (blocked || !available) return;
    const current = ++attempt.current;
    setProblem('');
    setConnecting(name || 'your device');
    if (name) setLastPeerName(name);
    const response = await run({ action: 'connect', address: endpoint.trim() }, FLOW);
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
  }

  function startAgain() {
    attempt.current += 1;
    setRequestId(undefined);
    setReceipt(undefined);
    setApprovedPeerId(undefined);
    setProblem('');
  }

  function close() { attempt.current += 1; onClose(); }

  async function decide(selected: PairingRequest, approve: boolean) {
    const current = attempt.current;
    setDeciding(true);
    const result = await run({ action: approve ? 'approve_pairing' : 'reject_pairing', requestId: selected.id }, FLOW);
    setDeciding(false);
    if (current !== attempt.current || !result?.ok) return;
    if (approve) setApprovedPeerId(selected.peerId); else close();
  }

  const title = request ? 'Check the code' : connecting ? `Connecting to ${connecting}…` : ended ? `${otherName || 'The other device'} stopped responding` : 'Add a device';
  const subtitle = request ? `${request.peerName} should show the same code.` : connecting ? 'Keep OneConnect open on both devices.' : ended ? `Make sure OneConnect is open on ${otherName || 'it'}, then try again.` : undefined;
  return <Modal title={title} subtitle={subtitle} onClose={close}>
    {request ? <div className="verify-content"><div className="verification-code" aria-label={`Verification code ${request.verificationCode}`}>{request.verificationCode}</div>
      {request.approvedLocally ? <div className="waiting-label" role="status"><Radio size={18} /> Waiting for {request.peerName}…</div> : <p>Only continue if both screens show this code.</p>}
      <div className="modal-actions"><button className="button secondary" disabled={blocked || !available} onClick={() => void decide(request, false)}>Cancel</button><button className="button primary" disabled={blocked || !canApprovePairing(available, request, true)} onClick={() => void decide(request, true)}><ShieldCheck size={17} />Codes match</button></div>
    </div> : connecting ? <div className="pair-connection-state" role="status"><div className="fingerprint-art"><LoaderCircle size={35} className="spin" /></div><small>The code to check appears when both devices are connected.</small></div> : ended ? <div className="pair-connection-state"><div className="fingerprint-art"><Radio size={35} /></div><button className="button primary" disabled={blocked || !available} onClick={startAgain}>Try again <ArrowRight size={17} /></button></div> : <>
      {available ? <PairingCodeCard {...pairingCode} onRenew={() => void renew()} /> : <div className="inline-notice">{data ? 'The connection service is unavailable. Close this window and use Retry to reconnect.' : 'Open the OneConnect desktop app to add devices.'}</div>}
      {Boolean(data?.pairingRequests.length) && <div className="nearby-list"><div className="section-label"><span>Waiting to connect</span></div>{data?.pairingRequests.map((incoming) => <button key={incoming.id} className="nearby-device" aria-label={`Review request from ${incoming.peerName}`} disabled={blocked || !available} onClick={() => setRequestId(incoming.id)}><ShieldCheck size={21} /><span><strong>{incoming.peerName}</strong><small>Check the code before adding</small></span><ArrowRight size={18} /></button>)}</div>}
      <div className="section-label"><span>Nearby</span><span className="scanning-label"><span className={`status-dot ${discovery ? 'online' : ''}`} />{discovery ? 'Looking…' : available ? 'Discovery unavailable' : 'Desktop app required'}</span></div>
      <div className="nearby-list">{peers.length ? peers.map((peer) => <div key={peer.id} className="nearby-device"><span className="device-icon"><DeviceIcon type={peer.deviceType} platform={peer.platform} /></span><span><strong>{peer.name}</strong><small>{deviceTypeLabel(peer.deviceType, peer.platform)}</small></span><button className="button small primary" aria-label={`Add ${peer.name}, ${deviceTypeLabel(peer.deviceType, peer.platform)}`} disabled={blocked || !available} onClick={() => void connect(peer.address, peer.name)}>Add</button></div>) : <p>Nothing nearby yet. Open OneConnect on your other device, on the same network.</p>}</div>
      <button className="text-button subtle other-ways" aria-expanded={otherWays} onClick={() => setOtherWays((open) => !open)}>Other ways <ChevronDown size={15} /></button>
      {otherWays && <form className="address-form" onSubmit={(event) => { event.preventDefault(); void connect(address); }}><label htmlFor="peer-address">Connect by address</label><div className="input-with-button"><Globe2 size={18} /><input id="peer-address" placeholder="192.168.1.20:45454" autoComplete="off" value={address} onChange={(event) => setAddress(event.target.value)} disabled={!available || Boolean(connecting)} /><button type="submit" aria-label="Connect to address" disabled={!available || blocked || !address.trim()}><ArrowRight size={20} /></button></div><small>Use an address from Settings on your other device. A Tailscale address works too.</small></form>}
    </>}{(problem || error) && <p className="error-text" role="alert">{problem || error}</p>}
  </Modal>;
}
