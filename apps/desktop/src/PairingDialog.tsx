import { useEffect, useRef, useState } from 'react';
import { ArrowRight, ChevronDown, Globe2, LoaderCircle, Radio, ShieldCheck } from 'lucide-react';
import PairingCodeCard from './PairingCodeCard';
import ShareSetup from './ShareSetup';
import { usePairingCode } from './use-pairing-code';
import { DeviceIcon, Modal, deviceTypeLabel } from './components';
import { canApprovePairing } from './model';
import type { Action, ConnectReceipt, PairingRequest, Peer, ServiceResponse, Snapshot } from './model';
import { t } from './i18n';
import BluetoothDevices from './BluetoothDevices';

interface Props {
  data?: Snapshot;
  available: boolean;
  initialRequestId?: string;
  /** Nearby › Add from elsewhere: connect to this device straight away. */
  connectTo?: Peer;
  run: (action: Action, key?: string) => Promise<ServiceResponse | undefined>;
  /** Errors from this flow only. */
  error?: string;
  onClose: () => void;
}
const FLOW = 'add-device';
export default function PairingDialog({ data, available, error = '', initialRequestId, connectTo, run, onClose }: Props) {
  const [address, setAddress] = useState('');
  const [requestId, setRequestId] = useState(initialRequestId);
  const [receipt, setReceipt] = useState<ConnectReceipt>();
  const [connecting, setConnecting] = useState<string | false>(false);
  const [deciding, setDeciding] = useState(false);
  const [problem, setProblem] = useState('');
  const [approvedPeerId, setApprovedPeerId] = useState<string>();
  const [lastPeerName, setLastPeerName] = useState('');
  const [otherWays, setOtherWays] = useState(false);
  /** Requests already listed when a Bluetooth connection started; the new one is that device's. */
  const [bluetoothFrom, setBluetoothFrom] = useState<string[]>();
  /** A newly added device gets one "Choose what to share" step. */
  const [setupPeerId, setSetupPeerId] = useState<string>();
  const setupPeer = data?.peers.find((peer) => peer.id === setupPeerId && peer.paired);
  const showCode = available && !requestId && !connecting && !setupPeerId;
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
  const requestPeer = request && data?.peers.find((peer) => peer.id === request.peerId);

  useEffect(() => { if (request) setLastPeerName(request.peerName); }, [request]);
  useEffect(() => {
    if (!bluetoothFrom || requestId) return;
    const fresh = data?.pairingRequests.find((item) => !bluetoothFrom.includes(item.id));
    if (fresh) { setBluetoothFrom(undefined); setRequestId(fresh.id); }
  }, [bluetoothFrom, data?.pairingRequests, requestId]);
  useEffect(() => { if (pairingComplete && completedPeer && !setupPeerId) { attempt.current += 1; setSetupPeerId(completedPeer); } }, [pairingComplete, completedPeer, setupPeerId]);
  useEffect(() => {
    if (!available) { attempt.current += 1; setConnecting(false); }
  }, [available]);
  useEffect(() => () => { attempt.current += 1; }, []);
  const started = useRef(false);
  useEffect(() => {
    if (started.current || !connectTo || !available) return;
    started.current = true;
    void connect(connectTo.address, connectTo.name);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connectTo, available]);
  // Codes renew quietly before they expire, so nobody races a countdown.
  const { code, remaining, loading, error: codeError, renew } = pairingCode;
  useEffect(() => { if (showCode && code && remaining === 0 && !loading && !codeError) void renew(); }, [showCode, code, remaining, loading, codeError, renew]);
  useEffect(() => {
    const matched = data?.invitationMatch;
    if (setupPeerId || !pairingCode.code || !matched || matched.invitationId !== pairingCode.code.id) return;
    if (!matched.active) { setRequestId(matched.sessionId); return; }
    const selected = data.pairingRequests.find(item => item.id === matched.sessionId && item.peerId === matched.peerId);
    if (selected && requestId !== selected.id) setRequestId(selected.id);
    // Only once its request is gone: the scan finished pairing.
    else if (!selected && data.peers.some(peer => peer.id === matched.peerId && peer.paired && peer.online)) setSetupPeerId(matched.peerId);
  }, [pairingCode.code, data, requestId, setupPeerId]);

  async function connect(endpoint: string, name = '') {
    if (blocked || !available) return;
    const current = ++attempt.current;
    setProblem('');
    setConnecting(name || t('pairing.yourDevice'));
    if (name) setLastPeerName(name);
    const response = await run({ action: 'connect', address: endpoint.trim() }, FLOW);
    if (current !== attempt.current) return;
    setConnecting(false);
    if (!response?.ok) return;
    const connected = response.connection;
    if (!connected || (!connected.paired && !connected.pairingRequestId)) {
      setProblem(t('pairing.unconfirmed'));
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

  if (setupPeer) return <Modal title={t('setup.title', { device: setupPeer.name })} onClose={close}><ShareSetup peer={setupPeer} run={run} onDone={close} /></Modal>;
  const other = otherName || t('pairing.otherDevice');
  const title = request?.fromCode
    ? request.approvedLocally ? t('pairing.waiting', { device: request.peerName }) : t('pairing.addTitle', { device: request.peerName, type: deviceTypeLabel(requestPeer?.deviceType, requestPeer?.platform) })
    : request ? t('pairing.checkTitle') : connecting ? t('pairing.connecting', { device: connecting }) : ended ? t('pairing.ended', { device: other }) : t('pairing.title');
  const subtitle = request?.fromCode
    ? t(request.approvedLocally ? 'pairing.addWaitingHelp' : 'pairing.scannedHelp', { device: request.peerName })
    : request ? t('pairing.checkSubtitle', { device: request.peerName }) : connecting ? t('pairing.keepOpen') : ended ? t('pairing.endedHelp', { device: otherName || t('pairing.it') }) : undefined;
  return <Modal title={title} subtitle={subtitle} onClose={close}>
    {request?.fromCode ? <div className="verify-content">
      {request.approvedLocally && <div className="waiting-label" role="status"><Radio size={18} /> {t('pairing.waiting', { device: request.peerName })}</div>}
      <div className="modal-actions"><button className="button secondary" disabled={blocked || !available} onClick={() => void decide(request, false)}>{t(request.approvedLocally ? 'action.cancel' : 'action.notNow')}</button>{!request.approvedLocally && <button className="button primary" disabled={blocked || !canApprovePairing(available, request, true)} onClick={() => void decide(request, true)}><ShieldCheck size={17} />{t('action.add')}</button>}</div>
    </div> : request ? <div className="verify-content"><div className="verification-code" aria-label={t('pairing.codeLabel', { code: request.verificationCode })}>{request.verificationCode}</div>
      {request.approvedLocally ? <div className="waiting-label" role="status"><Radio size={18} /> {t('pairing.waiting', { device: request.peerName })}</div> : <p>{t('pairing.onlyIfMatch')}</p>}
      <div className="modal-actions"><button className="button secondary" disabled={blocked || !available} onClick={() => void decide(request, false)}>{t('action.cancel')}</button><button className="button primary" disabled={blocked || !canApprovePairing(available, request, true)} onClick={() => void decide(request, true)}><ShieldCheck size={17} />{t('action.codesMatch')}</button></div>
    </div> : connecting ? <div className="pair-connection-state" role="status"><div className="fingerprint-art"><LoaderCircle size={35} className="spin" /></div><small>{t('pairing.codeAppears')}</small></div> : ended ? <div className="pair-connection-state"><div className="fingerprint-art"><Radio size={35} /></div><button className="button primary" disabled={blocked || !available} onClick={startAgain}>{t('action.tryAgain')} <ArrowRight size={17} /></button></div> : <>
      {available ? <PairingCodeCard {...pairingCode} onRenew={() => void renew()} /> : <div className="inline-notice">{data ? t('pairing.serviceDown') : t('pairing.desktopOnly')}</div>}
      {Boolean(data?.pairingRequests.length) && <div className="nearby-list"><div className="section-label"><span>{t('pairing.waitingToConnect')}</span></div>{data?.pairingRequests.map((incoming) => <button key={incoming.id} className="nearby-device" aria-label={t('pairing.reviewNamed', { device: incoming.peerName })} disabled={blocked || !available} onClick={() => setRequestId(incoming.id)}><ShieldCheck size={21} /><span><strong>{incoming.peerName}</strong><small>{t(incoming.fromCode ? 'pairing.scannedListHint' : 'pairing.checkBeforeAdding')}</small></span><ArrowRight size={18} /></button>)}</div>}
      <div className="section-label"><span>{t('nearby.title')}</span><span className="scanning-label"><span className={`status-dot ${discovery ? 'connected' : ''}`} />{discovery ? t('nearby.looking') : available ? t('nearby.unavailable') : t('pairing.desktopRequired')}</span></div>
      <div className="nearby-list">{peers.length ? peers.map((peer) => <div key={peer.id} className="nearby-device"><span className="device-icon"><DeviceIcon type={peer.deviceType} platform={peer.platform} /></span><span><strong>{peer.name}</strong><small>{deviceTypeLabel(peer.deviceType, peer.platform)}</small></span><button className="button small primary" aria-label={t('nearby.addNamed', { device: peer.name, type: deviceTypeLabel(peer.deviceType, peer.platform) })} disabled={blocked || !available} onClick={() => void connect(peer.address, peer.name)}>{t('action.add')}</button></div>) : <p>{t('nearby.empty')}</p>}</div>
      <BluetoothDevices available={available} disabled={blocked} onConnecting={() => setBluetoothFrom(data?.pairingRequests.map((item) => item.id) ?? [])} />
      <button className="text-button subtle other-ways" aria-expanded={otherWays} onClick={() => setOtherWays((open) => !open)}>{t('pairing.otherWays')} <ChevronDown size={15} /></button>
      {otherWays && <form className="address-form" onSubmit={(event) => { event.preventDefault(); void connect(address); }}><label htmlFor="peer-address">{t('pairing.byAddress')}</label><div className="input-with-button"><Globe2 size={18} /><input id="peer-address" placeholder={t('pairing.addressExample')} autoComplete="off" value={address} onChange={(event) => setAddress(event.target.value)} disabled={!available || Boolean(connecting)} /><button type="submit" aria-label={t('pairing.connectAddress')} disabled={!available || blocked || !address.trim()}><ArrowRight size={20} /></button></div><small>{t('pairing.addressHelp')}</small></form>}
    </>}{(problem || error) && <p className="error-text" role="alert">{problem || error}</p>}
  </Modal>;
}
