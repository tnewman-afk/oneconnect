import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDownLeft, ArrowRight, Check, Clipboard, Copy, Folder, Globe2, HelpCircle, History, Image, Link2, LoaderCircle, Monitor, Plus, Radio, Search, Send, Settings2, ShieldCheck, Wifi, X } from 'lucide-react';
import { Brand, DeviceIcon, EmptyState, Modal, TransferRow, deviceTypeLabel } from './components';
import DeviceDetail from './DeviceDetail';
import Library from './Library';
import BatteryStatus from './BatteryStatus';
import BatchPanel from './BatchPanel';
import PairingDialog from './PairingDialog';
import ConnectionAddresses from './ConnectionAddresses';
import { deviceStatus, friendlyError, isActive, isLink, nameProblem, shareableText } from './model';
import type { Peer } from './model';
import * as service from './service';
import { actionKey, useService } from './use-service';
import { useFileQueue } from './use-file-queue';
import { useWindowMotion } from './use-window-motion';

type Page = 'devices' | 'activity' | 'photos' | 'files' | 'settings';
type ThemeChoice = 'system' | 'light' | 'dark';
const pages = [
  { id: 'devices' as const, title: 'Devices', icon: Monitor },
  { id: 'activity' as const, title: 'Activity', icon: History },
  { id: 'files' as const, title: 'Shared files', icon: Folder },
  { id: 'photos' as const, title: 'Photos', icon: Image },
];
const titles: Record<Page, string> = { devices: 'Devices', activity: 'Activity', photos: 'Photos', files: 'Shared files', settings: 'Settings' };
const THEME_KEY = 'oneconnect.ui.v2.theme';
function getTheme(): ThemeChoice {
  try { const stored = localStorage.getItem(THEME_KEY); return stored === 'light' || stored === 'dark' ? stored : 'system'; } catch { return 'system'; }
}
function systemTheme(): 'light' | 'dark' {
  return typeof window.matchMedia === 'function' && window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
}
const PAIRING = 'add-device';
const RENAME = 'rename_local';

export default function App() {
  useWindowMotion();
  const state = useService();
  const fileQueue = useFileQueue();
  const { data, available, loading, connectionError, run, refresh, pending, errorFor, clearError, setError } = state;
  const [page, setPage] = useState<Page>('devices');
  const [theme, setTheme] = useState<ThemeChoice>(getTheme);
  const [search, setSearch] = useState('');
  const [pairing, setPairing] = useState(false);
  const [pairingId, setPairingId] = useState<string>();
  const [selectedId, setSelectedId] = useState<string>();
  const [toast, setToast] = useState('');
  const [help, setHelp] = useState(false);
  const [deviceName, setDeviceName] = useState<string>();
  const searchRef = useRef<HTMLInputElement>(null);
  const allPeers = data?.peers ?? [];
  const peers = allPeers.filter((peer) => peer.paired);
  const nearby = allPeers.filter((peer) => !peer.paired && !data?.pairingRequests.some((request) => request.peerId === peer.id));
  const selectedPeer = peers.find((peer) => peer.id === selectedId);
  const filteredPeers = peers.filter((peer) => `${peer.name} ${peer.platform}`.toLowerCase().includes(search.toLowerCase()));
  const transfers = data?.transfers ?? [];
  const messages = data?.messages ?? [];
  const activeCount = transfers.filter(isActive).length;
  const localName = data?.localDevice.name ?? '';
  const nameDraft = deviceName ?? localName;
  const nameError = deviceName !== undefined ? nameProblem(deviceName) : '';
  const peerName = (id: string) => allPeers.find((peer) => peer.id === id)?.name ?? 'Device';

  useEffect(() => {
    const apply = () => { document.documentElement.dataset.theme = theme === 'system' ? systemTheme() : theme; };
    apply();
    try { if (theme === 'system') localStorage.removeItem(THEME_KEY); else localStorage.setItem(THEME_KEY, theme); } catch { /* UI preferences are optional. */ }
    if (theme !== 'system' || typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia('(prefers-color-scheme: light)');
    query.addEventListener?.('change', apply);
    return () => query.removeEventListener?.('change', apply);
  }, [theme]);
  useEffect(() => { window.scrollTo(0, 0); }, [page]);
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(''), 4500);
    return () => window.clearTimeout(timer);
  }, [toast]);
  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      const command = event.ctrlKey || event.metaKey;
      if (command && event.key.toLowerCase() === 'k') { event.preventDefault(); setPage('devices'); window.setTimeout(() => searchRef.current?.focus()); }
      if (command && event.key.toLowerCase() === 'n') { event.preventDefault(); setPairingId(undefined); setPairing(true); }
      if (command && event.key === ',') { event.preventDefault(); setPage('settings'); }
      if (event.key === 'F1') { event.preventDefault(); setHelp(true); }
    };
    document.addEventListener('keydown', keydown);
    return () => document.removeEventListener('keydown', keydown);
  }, []);
  async function copy(text: string) {
    try { await service.writeClipboard(text); setToast('Copied.'); }
    catch (failure) { setToast(friendlyError(failure)); }
  }
  async function sendFiles(peer: Peer) {
    if (!available || !peer.online || fileQueue.busy) return;
    if (await fileQueue.choose(peer.id)) { setSelectedId(undefined); setPage('activity'); }
  }
  /** One click: read this PC's clipboard and send it, with no page change. */
  const sendClipboard = useCallback(async (peer: Peer) => {
    const key = `clipboard:${peer.id}`;
    const response = await run(async () => {
      const text = await service.readClipboard();
      if (!text.trim()) throw new Error('Your clipboard is empty. Copy some text first.');
      if (!shareableText(text)) throw new Error('That clipboard is too large to send. Send it as a file instead.');
      return service.perform({ action: 'send_text', peerId: peer.id, text, kind: 'clipboard' });
    }, key);
    if (response) setToast(`Clipboard sent to ${peer.name}.`);
  }, [run]);
  function openPairing(id?: string) { clearError(PAIRING); setPairingId(id); setPairing(true); }
  function saveName() {
    if (deviceName === undefined || nameError || deviceName.trim() === localName) { setDeviceName(undefined); return; }
    void run({ action: 'rename_local', name: deviceName.trim() }).then((response) => { if (response) { setDeviceName(undefined); setToast('Name saved. Your other devices see it now.'); } });
  }

  const serviceProblem = !available || connectionError;
  return <div className="app-shell">
    <a href="#main-content" className="skip-link">Skip to content</a>
    <aside className="sidebar"><div className="sidebar-brand"><Brand /></div><nav aria-label="Main navigation">{pages.map(({ id, title, icon: Icon }) => <button key={id} className={`nav-item ${page === id ? 'active' : ''}`} onClick={() => setPage(id)} aria-current={page === id ? 'page' : undefined}><Icon size={19} /><span>{title}</span>{id === 'activity' && activeCount > 0 && <span className="nav-count" aria-label={`${activeCount} in progress`}>{activeCount}</span>}</button>)}</nav>
      <div className="sidebar-bottom"><div className="local-device-mini"><span className="mini-device-icon"><DeviceIcon type={data?.localDevice.deviceType} platform={data?.localDevice.platform ?? 'windows'} size={19} /></span><div><span className="identity-label">This PC</span><strong title={localName}>{localName || 'Starting…'}</strong></div></div><button className={`nav-item ${page === 'settings' ? 'active' : ''}`} onClick={() => setPage('settings')} aria-current={page === 'settings' ? 'page' : undefined}><Settings2 size={19} />Settings</button><button className="nav-item" onClick={() => setHelp(true)}><HelpCircle size={19} />Help</button></div>
    </aside>
    <div className="main-shell">
      <main id="main-content"><div className="page-heading"><h1>{titles[page]}</h1>{page === 'devices' && <div className="page-heading-actions">{peers.length > 0 && <div className="search-field"><Search size={16} /><input ref={searchRef} aria-label="Find a device" placeholder="Find a device" value={search} onChange={(event) => setSearch(event.target.value)} /><kbd>Ctrl K</kbd></div>}<button className="button primary pair-button" onClick={() => openPairing()}><Plus size={18} />Add device</button></div>}</div>
        {serviceProblem && <div className={`service-banner ${connectionError ? 'has-error' : ''}`} role={connectionError ? 'alert' : 'status'}><span className="banner-icon">{loading ? <LoaderCircle size={18} className="spin" /> : <Radio size={18} />}</span><div><strong>{loading ? 'Starting the connection service…' : service.nativeAvailable ? 'The connection service isn’t responding' : 'This is a preview of the desktop app'}</strong><span>{connectionError || (service.nativeAvailable ? 'Checking the connection service on this PC.' : 'Open the OneConnect app to find and add devices.')}</span></div>{service.nativeAvailable && <button className="text-button" onClick={() => void refresh()}>Retry <ArrowRight size={15} /></button>}</div>}
        {(data?.pairingRequests.length ?? 0) > 0 && !pairing && <div className="pair-request-banner"><ShieldCheck size={20} /><div><strong>{data?.pairingRequests[0]?.peerName} wants to connect</strong><span>Check the code on both screens before adding it.</span></div><button className="button small primary" onClick={() => openPairing(data?.pairingRequests[0]?.id)}>Review <ArrowRight size={15} /></button></div>}
        {fileQueue.error && <p className="queue-error" role="alert">{fileQueue.error}</p>}

        {page === 'devices' && <div className="page-content">
          {peers.length === 0 && !search ? <section className="panel empty-devices"><h2>No devices yet</h2><p>Add a phone or computer to send files, share your clipboard, control media and more.</p><button className="button primary" onClick={() => openPairing()}><Plus size={18} />Add device</button><small>OneConnect works on your own network. No account needed.</small></section>
            : <section className="device-section" aria-label="Your devices">{filteredPeers.length ? <div className="device-grid">{filteredPeers.map((peer) => <button className="device-card" key={peer.id} onClick={() => setSelectedId(peer.id)} aria-label={`${peer.name}, ${deviceTypeLabel(peer.deviceType, peer.platform)}, ${deviceStatus(available, peer)}`}><div className="device-card-top"><span className={`device-icon ${peer.online && available ? 'connected' : ''}`}><DeviceIcon type={peer.deviceType} platform={peer.platform} size={27} /></span><span className={`device-state ${peer.online && available ? 'online' : ''}`}><span className="status-dot" />{deviceStatus(available, peer)}</span></div><strong>{peer.name}</strong><span className="device-platform">{deviceTypeLabel(peer.deviceType, peer.platform)}</span><BatteryStatus peer={peer} available={available} /></button>)}</div> : <div className="quiet-empty"><span>No devices match that search.</span><button className="text-button" onClick={() => setSearch('')}>Clear search</button></div>}</section>}
          {nearby.length > 0 && <section className="device-section nearby-section" aria-label="Nearby"><div className="section-heading"><h2>Nearby</h2><span className="scanning-label"><span className={`status-dot ${data?.discoveryRunning ? 'online' : ''}`} />{data?.discoveryRunning ? 'Looking…' : 'Discovery unavailable'}</span></div><div className="nearby-list">{nearby.map((peer) => <div key={peer.id} className="nearby-device"><span className="device-icon"><DeviceIcon type={peer.deviceType} platform={peer.platform} /></span><span><strong>{peer.name}</strong><small>{deviceTypeLabel(peer.deviceType, peer.platform)}</small></span><button className="button small secondary" onClick={() => openPairing()}>Add</button></div>)}</div></section>}
          {transfers.length > 0 && <section className="panel recent-panel"><div className="section-heading"><h2>Recent activity</h2><button className="text-button subtle" onClick={() => setPage('activity')}>View all <ArrowRight size={15} /></button></div>{[...transfers].reverse().slice(0, 3).map((transfer) => <TransferRow key={transfer.id} transfer={transfer} peerName={peerName(transfer.peerId)} pending={pending(actionKey({ action: 'cancel_transfer', transferId: transfer.id }))} onCancel={() => void run({ action: 'cancel_transfer', transferId: transfer.id })} />)}</section>}
        </div>}

        {page === 'activity' && <div className="page-content activity-page">{fileQueue.batch && <BatchPanel batch={fileQueue.batch} cancelling={fileQueue.cancelling} onCancel={() => void fileQueue.cancel()} />}
          <section className="panel transfer-list" aria-label="Files"><div className="section-heading"><h2>Files</h2><span className="small-muted">{activeCount ? `${activeCount} in progress` : ''}</span></div>{transfers.length ? [...transfers].reverse().map((transfer) => <TransferRow key={transfer.id} transfer={transfer} peerName={peerName(transfer.peerId)} pending={pending(actionKey({ action: 'cancel_transfer', transferId: transfer.id }))} onCancel={() => void run({ action: 'cancel_transfer', transferId: transfer.id })} />) : <EmptyState icon={<ArrowDownLeft size={31} />} title="No files yet" description="Files you send and receive appear here." />}{data?.receiveDirectory && <div className="receive-location"><Folder size={17} /><span>Received files are saved to <code>{data.receiveDirectory}</code></span></div>}</section>
          <section className="panel inbox-panel" aria-label="Messages"><div className="section-heading"><h2>Messages</h2></div>{messages.length ? <div className="message-list">{[...messages].reverse().map((message) => { const link = message.kind === 'link' || isLink(message.text); const sent = message.direction === 'send'; const kind = message.kind === 'clipboard' ? 'Clipboard' : link ? 'Link' : 'Text'; return <article className="message-card" key={message.id}><div className="message-heading"><span className="message-icon">{link ? <Link2 size={18} /> : message.kind === 'clipboard' ? <Clipboard size={18} /> : <Send size={18} />}</span><div><strong>{sent ? `To ${peerName(message.peerId)}` : peerName(message.peerId)}</strong><span>{kind} <i>·</i> <time dateTime={new Date(message.receivedAt * 1000).toISOString()}>{new Date(message.receivedAt > 1e12 ? message.receivedAt : message.receivedAt * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>{sent && <> <i>·</i> {message.delivery === 'opened' ? 'Opened' : message.delivery === 'delivered' ? 'Delivered' : 'Sent'}</>}</span></div><button className="icon-button" disabled={!available} aria-label={`Copy ${link ? 'link' : 'text'} ${sent ? 'to' : 'from'} ${peerName(message.peerId)}`} onClick={() => { void copy(message.text); if (!sent) void run({ action: 'mark_opened', messageId: message.id }, `opened:${message.id}`); }}><Copy size={17} /></button></div><p>{message.text}</p></article>; })}</div> : <EmptyState icon={<Send size={31} />} title="No messages yet" description="Text, links and clipboard items from your devices appear here." />}</section>
        </div>}

        {(page === 'photos' || page === 'files') && <div className="page-content"><Library photos={page === 'photos'} data={data} available={available} service={state} /></div>}

        {page === 'settings' && <div className="page-content settings-grid">
          <section className="panel settings-panel" aria-labelledby="this-pc"><div className="section-heading"><h2 id="this-pc">This PC</h2></div><form onSubmit={(event) => { event.preventDefault(); saveName(); }}><label className="field-label" htmlFor="device-name">Name</label><div className="input-with-button rename-input"><input id="device-name" value={nameDraft} onChange={(event) => { setDeviceName(event.target.value); clearError(RENAME); }} onKeyDown={(event) => { if (event.key === 'Escape') setDeviceName(undefined); }} maxLength={80} disabled={!available} aria-invalid={Boolean(nameError) || undefined} aria-describedby="device-name-help" /><button type="submit" disabled={!available || pending(RENAME) || deviceName === undefined || Boolean(nameError) || deviceName.trim() === localName}>{pending(RENAME) ? <LoaderCircle size={17} className="spin" /> : <Check size={19} />}<span>Save</span></button></div><p className="field-help" id="device-name-help">{nameError || errorFor(RENAME) || (localName ? `Your other devices see this PC as “${nameDraft.trim() || localName}”.` : 'Your other devices see this name.')}</p></form>
            <ConnectionAddresses available={available} port={data?.localDevice.port} onCopy={copy} />
            <div className="setting-row"><div><strong>Received files</strong><p>{data?.receiveDirectory ?? 'Available in the desktop app'}</p></div><Folder size={19} className="muted-text" /></div></section>
          <section className="panel settings-panel" aria-labelledby="appearance"><div className="section-heading"><h2 id="appearance">Appearance</h2></div><fieldset className="choice-field"><legend className="field-label">Theme</legend><div className="segmented">{(['system', 'light', 'dark'] as const).map((choice) => <label key={choice} className={theme === choice ? 'selected' : ''}><input type="radio" name="theme" value={choice} checked={theme === choice} onChange={() => setTheme(choice)} />{choice === 'system' ? 'Match system' : choice === 'light' ? 'Light' : 'Dark'}</label>)}</div></fieldset>
            <div className="setting-row"><div><strong>About</strong><p>OneConnect 0.1 · Early access</p></div></div></section>
        </div>}
      </main>
    </div>
    {pairing && <PairingDialog data={data} available={available} error={errorFor(PAIRING)} initialRequestId={pairingId} run={(action, key = PAIRING) => run(action, key)} onClose={() => { clearError(PAIRING); setPairing(false); }} />}
    {selectedPeer && <DeviceDetail peer={selectedPeer} localBattery={data?.localBattery} available={available} service={state} filesBusy={fileQueue.busy} filesError={fileQueue.error} clipboardPending={pending(`clipboard:${selectedPeer.id}`)} clipboardError={errorFor(`clipboard:${selectedPeer.id}`)} onFiles={(peer) => void sendFiles(peer)} onCopy={copy} onClose={() => { setError(`clipboard:${selectedPeer.id}`, ''); setSelectedId(undefined); }} onClipboard={(peer) => void sendClipboard(peer)} />}
    {help && <Modal title="Help" subtitle="Connections and sharing" onClose={() => setHelp(false)}><div className="help-list"><div><Wifi size={23} /><h3>Start on the same network</h3><p>Open OneConnect on both devices. If they don’t appear under Nearby, check that your Wi‑Fi lets devices reach each other.</p></div><div><Globe2 size={23} /><h3>Connect by address</h3><p>Add device › Other ways › Connect by address. Enter an address from Settings on the other device. A Tailscale address works too.</p></div><div><ShieldCheck size={23} /><h3>Check the code</h3><p>Both screens show the same code. Choose Codes match on each device. You can forget a device at any time from its page.</p></div><div><Monitor size={23} /><h3>Private by design</h3><p>Connections are direct and encrypted, with no account. Clipboard is read only when you choose Send clipboard, or when you turn on Use your clipboard for a device.</p></div></div><div className="shortcut-row"><span><kbd>Ctrl K</kbd> Find a device</span><span><kbd>Ctrl N</kbd> Add device</span><span><kbd>Ctrl ,</kbd> Settings</span></div></Modal>}
    <div className="toast-region" role="status" aria-live="polite">{toast && <div className="toast"><span><Check size={16} /></span>{toast}<button className="icon-button" onClick={() => setToast('')} aria-label="Dismiss"><X size={15} /></button></div>}</div>
  </div>;
}
