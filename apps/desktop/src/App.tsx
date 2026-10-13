import { useEffect, useRef, useState } from 'react';
import { Activity, ArrowDownLeft, ArrowRight, ArrowUpRight, Check, ChevronRight, Clipboard, Copy, FileUp, Folder, Globe2, HelpCircle, Image, Inbox, Laptop, Link2, LoaderCircle, Monitor, Moon, Plus, Radio, Search, Send, Settings2, ShieldCheck, Smartphone, Sparkles, Sun, Wifi, X } from 'lucide-react';
import { Brand, DeviceScene, EmptyState, Modal, PlatformIcon, TransferRow } from './components';
import DeviceDetail from './DeviceDetail';
import BatteryStatus from './BatteryStatus';
import BatchPanel from './BatchPanel';
import PairingDialog from './PairingDialog';
import { canSend, friendlyError, isActive, isComplete, readableBytes, shareableText } from './model';
import type { Peer } from './model';
import * as service from './service';
import { useService } from './use-service';
import { useFileQueue } from './use-file-queue';

type Page = 'devices' | 'transfers' | 'clipboard' | 'inbox' | 'photos' | 'settings';
type Theme = 'dark' | 'light';
const pages = [
  { id: 'devices' as const, title: 'Devices', icon: Monitor },
  { id: 'transfers' as const, title: 'Transfers', icon: ArrowUpRight },
  { id: 'clipboard' as const, title: 'Clipboard', icon: Clipboard },
  { id: 'inbox' as const, title: 'Inbox', icon: Inbox },
  { id: 'photos' as const, title: 'Photos', icon: Image },
];
const titles: Record<Page, { eyebrow: string; title: string; description: string }> = {
  devices: { eyebrow: 'A LITTLE CLOSER', title: 'Your devices. One place.', description: 'Move between your screens without missing a beat.' },
  transfers: { eyebrow: 'ON THE MOVE', title: 'Good things travel fast.', description: 'Send a file. Follow its journey. Get on with your day.' },
  clipboard: { eyebrow: 'PICK UP WHERE YOU LEFT OFF', title: 'Copy here. Send there.', description: 'A small shortcut between your screens.' },
  inbox: { eyebrow: 'FROM YOUR OTHER SCREEN', title: 'Right where you need it.', description: 'Text, links and clipboard shares from your trusted devices.' },
  photos: { eyebrow: 'ALL YOUR MOMENTS', title: 'A bigger picture.', description: 'Send your favourite photos straight to another screen.' },
  settings: { eyebrow: 'MAKE IT YOURS', title: 'A few personal touches.', description: 'Your device, your connections, your preferences.' },
};
function getTheme(): Theme {
  try { return localStorage.getItem('oneconnect.ui.v1.theme') === 'light' ? 'light' : 'dark'; } catch { return 'dark'; }
}

export default function App() {
  const state = useService();
  const fileQueue = useFileQueue();
  const { data, available, loading, busy, error, setError, run, refresh } = state;
  const [page, setPage] = useState<Page>('devices');
  const [theme, setTheme] = useState<Theme>(getTheme);
  const [search, setSearch] = useState('');
  const [pairing, setPairing] = useState(false);
  const [pairingId, setPairingId] = useState<string>();
  const [selectedId, setSelectedId] = useState<string>();
  const [destinationId, setDestinationId] = useState('');
  const [clipboard, setClipboard] = useState<string>();
  const [clipboardLoading, setClipboardLoading] = useState(false);
  const [toast, setToast] = useState('');
  const [help, setHelp] = useState(false);
  const [deviceName, setDeviceName] = useState('');
  const searchRef = useRef<HTMLInputElement>(null);
  const peers = data?.peers.filter((peer) => peer.paired) ?? [];
  const onlinePeers = peers.filter((peer) => peer.online);
  const selectedPeer = peers.find((peer) => peer.id === selectedId);
  const destination = onlinePeers.find((peer) => peer.id === destinationId) ?? onlinePeers[0];
  const filteredPeers = peers.filter((peer) => `${peer.name} ${peer.platform}`.toLowerCase().includes(search.toLowerCase()));
  const transfers = data?.transfers ?? [];
  const messages = data?.messages ?? [];
  const subtitle = titles[page];
  const sendAllowed = canSend(available, destination) && !busy;
  const completed = transfers.filter(isComplete);
  const activeCount = transfers.filter(isActive).length;
  const receivedCount = messages.length;

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try { localStorage.setItem('oneconnect.ui.v1.theme', theme); } catch { /* UI preferences are optional. */ }
  }, [theme]);
  useEffect(() => { window.scrollTo(0, 0); }, [page]);
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(''), 4500);
    return () => window.clearTimeout(timer);
  }, [toast]);
  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') { event.preventDefault(); setPage('devices'); searchRef.current?.focus(); }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'n') { event.preventDefault(); setPairing(true); }
    };
    document.addEventListener('keydown', keydown);
    return () => document.removeEventListener('keydown', keydown);
  }, []);
  async function loadClipboard() {
    setClipboardLoading(true);
    try { setClipboard(await service.readClipboard()); setError(''); }
    catch (failure) { setError(friendlyError(failure)); }
    finally { setClipboardLoading(false); }
  }
  async function copy(text: string) {
    try { await service.writeClipboard(text); setToast('Copied to this device.'); }
    catch (failure) { setError(friendlyError(failure)); }
  }
  async function sendFiles(peer = destination) {
    if (!canSend(available, peer) || busy || fileQueue.busy || !peer) return;
    if (await fileQueue.choose(peer.id)) { setSelectedId(undefined); setPage('transfers'); }
  }
  function showPeerClipboard(peer: Peer) { setDestinationId(peer.id); setSelectedId(undefined); setPage('clipboard'); }
  function openPairing(id?: string) { setPairingId(id); setPairing(true); }

  const destinationSelect = <div className="destination-field"><span>Send to</span><select aria-label="Destination device" value={destination?.id ?? ''} onChange={(event) => setDestinationId(event.target.value)} disabled={!available || !onlinePeers.length}>{onlinePeers.length ? onlinePeers.map((peer) => <option key={peer.id} value={peer.id}>{peer.name}</option>) : <option value="">Pair a device first</option>}</select><ChevronRight size={15} /></div>;
  const fileCard = <section className="panel send-panel"><div className="panel-heading"><span className="eyebrow">QUICK SEND</span><span className="keyboard-hint">FILES & PHOTOS</span></div><div className="send-art"><FileUp size={31} /><span className="send-art-spark spark-one" /><span className="send-art-spark spark-two" /></div><h3>From here to there.</h3><p>Choose up to 32 files. Send them to a trusted device, one at a time.</p>{destinationSelect}<button className="button primary full" onClick={() => void sendFiles()} disabled={!sendAllowed || fileQueue.busy}>{fileQueue.selecting ? <LoaderCircle size={17} className="spin" /> : <Plus size={18} />}{fileQueue.selecting ? 'Choosing files…' : 'Choose files'}</button>{fileQueue.busy && !fileQueue.selecting ? <button className="text-button queue-link" onClick={() => setPage('transfers')}>View your file queue <ArrowRight size={15} /></button> : <span className="under-button">{sendAllowed ? 'Encrypted all the way.' : 'Connect an online device to send.'}</span>}</section>;

  return <div className="app-shell">
    <a href="#main-content" className="skip-link">Skip to content</a>
    <aside className="sidebar"><div className="sidebar-brand"><Brand /></div><div className="workspace-label">YOUR SPACE</div><nav aria-label="Main navigation">{pages.map(({ id, title, icon: Icon }) => <button key={id} className={`nav-item ${page === id ? 'active' : ''}`} onClick={() => setPage(id)} aria-current={page === id ? 'page' : undefined}><Icon size={19} /><span>{title}</span>{id === 'transfers' && activeCount > 0 && <span className="nav-count">{activeCount}</span>}{id === 'inbox' && receivedCount > 0 && <span className="nav-count muted">{receivedCount}</span>}</button>)}</nav>
      <div className="sidebar-bottom"><div className="local-device-mini"><span className="mini-device-icon"><PlatformIcon platform={data?.localDevice.platform ?? 'windows'} size={19} /></span><div><strong>{data?.localDevice.name ?? 'This computer'}</strong><span><span className={`status-dot ${available ? 'online' : ''}`} />{available ? 'Ready to connect' : 'Not connected'}</span></div></div><button className={`nav-item ${page === 'settings' ? 'active' : ''}`} onClick={() => setPage('settings')} aria-current={page === 'settings' ? 'page' : undefined}><Settings2 size={19} />Settings</button><button className="nav-item" onClick={() => setHelp(true)}><HelpCircle size={19} />A little help</button><div className="build-label"><span>ONECONNECT</span><span>0.1 / EARLY ACCESS</span></div></div>
    </aside>
    <div className="main-shell"><header className="topbar"><div className="breadcrumb">Your space <ChevronRight size={13} /><span>{page === 'settings' ? 'Settings' : pages.find((item) => item.id === page)?.title}</span></div><div className="topbar-actions"><div className="search-field"><Search size={16} /><input ref={searchRef} aria-label="Search devices" placeholder="Find a device" value={search} onChange={(event) => { setSearch(event.target.value); if (page !== 'devices') setPage('devices'); }} /><kbd>Ctrl K</kbd></div><button className="icon-button theme-button" onClick={() => setTheme((current) => current === 'dark' ? 'light' : 'dark')} aria-label={`Use ${theme === 'dark' ? 'light' : 'dark'} theme`}>{theme === 'dark' ? <Sun size={19} /> : <Moon size={19} />}</button><div className="profile-chip" title="Your local device"><span>1</span></div></div></header>
      <main id="main-content"><div className="page-heading"><div><span className="eyebrow">{subtitle.eyebrow}</span><h1>{subtitle.title}</h1><p>{subtitle.description}</p></div><button className="button primary pair-button" onClick={() => openPairing()}><Plus size={18} />Pair a device</button></div>
        {(!available || error) && <div className={`service-banner ${error ? 'has-error' : ''}`} role={error ? 'alert' : 'status'}><span className="banner-icon">{loading ? <LoaderCircle size={18} className="spin" /> : <Radio size={18} />}</span><div><strong>{loading ? 'Starting your connection service…' : available ? 'Something needs your attention' : service.nativeAvailable ? 'Connection service needs a moment' : 'You’re looking at the desktop interface'}</strong><span>{error || (service.nativeAvailable ? 'Checking your local connection service.' : 'Open the native OneConnect app to discover devices and start sharing.')}</span></div>{service.nativeAvailable && <button className="text-button" onClick={() => { setError(''); void refresh(); }}>Retry <ArrowRight size={15} /></button>}</div>}
        {(data?.pairingRequests.length ?? 0) > 0 && <div className="pair-request-banner"><ShieldCheck size={20} /><div><strong>{data?.pairingRequests[0]?.peerName} wants to connect</strong><span>Check the code on both screens to pair.</span></div><button className="button small primary" onClick={() => openPairing(data?.pairingRequests[0]?.id)}>Check code <ArrowRight size={15} /></button></div>}

        {fileQueue.error && <p className="queue-error" role="alert">{fileQueue.error}</p>}

        {page === 'devices' && <div className="page-content dashboard-grid"><div className="primary-column"><section className="hero-panel"><div className="hero-copy"><span className="pill"><span className={`status-dot ${available ? 'online' : ''}`} />{available ? 'YOUR CONNECTIONS, YOUR CONTROL' : 'A NEW WAY TO CONNECT'}</span><h2>Less friction.<br /><span>More flow.</span></h2><p>Your phone. Your computer.<br />Better together.</p><button className="text-button" onClick={() => openPairing()}>{peers.length ? 'Connect another device' : 'Make your first connection'} <ArrowRight size={17} /></button></div><DeviceScene searching={available && data?.discoveryRunning === true} /></section>
          <section className="device-section"><div className="section-heading"><h2>Your devices <span>{peers.length.toString().padStart(2, '0')}</span></h2><span className="scanning-label"><span className={`status-dot ${available && data?.discoveryRunning ? 'online' : ''}`} />{available && data?.discoveryRunning ? 'Looking nearby' : 'Local connections'}</span></div>{filteredPeers.length ? <div className="device-grid">{filteredPeers.map((peer, index) => <button className="device-card" key={peer.id} style={{ animationDelay: `${index * 45}ms` }} onClick={() => setSelectedId(peer.id)}><div className="device-card-top"><span className={`device-icon ${peer.online ? 'connected' : ''}`}><PlatformIcon platform={peer.platform} size={27} /></span><span className={`device-state ${peer.online && available ? 'online' : ''}`}><span className="status-dot" />{peer.online && available ? 'Online' : 'Offline'}</span></div><strong>{peer.name}</strong><span className="device-platform">{peer.platform} <i>·</i> Paired</span><BatteryStatus peer={peer} available={available} /><span className="device-card-footer"><ShieldCheck size={14} />Trusted connection <ArrowUpRight size={16} /></span></button>)}</div> : <div className="empty-device-card"><div className="empty-device-pair"><Monitor size={29} /><span /><Smartphone size={23} /></div><div><h3>{search ? 'No devices match that search.' : 'Meet your next connection.'}</h3><p>{search ? 'Try a different name or clear the search.' : 'Add a phone or computer. Keep the things you need close.'}</p></div><button className="icon-button round" aria-label={search ? 'Clear search' : 'Pair your first device'} onClick={() => search ? setSearch('') : openPairing()}>{search ? <X size={18} /> : <Plus size={20} />}</button></div>}</section>
          <section className="panel recent-panel"><div className="section-heading"><h2>Recently moved</h2><button className="text-button subtle" onClick={() => setPage('transfers')}>View all <ArrowRight size={15} /></button></div>{transfers.length ? [...transfers].reverse().slice(0, 3).map((transfer) => <TransferRow key={transfer.id} transfer={transfer} peerName={peers.find((peer) => peer.id === transfer.peerId)?.name ?? 'Device'} busy={busy} onCancel={() => void run({ action: 'cancel_transfer', transferId: transfer.id })} />) : <div className="quiet-empty"><Activity size={20} /><span>Every file has a journey. Yours will appear here.</span></div>}</section>
        </div><aside className="secondary-column">{fileCard}<section className="panel connection-guide"><span className="eyebrow">IT STARTS WITH HELLO</span><h3>Three steps.<br />A closer connection.</h3><ol><li><span>01</span><div><strong>Open on both devices</strong><p>OneConnect for Windows, Linux or Android.</p></div></li><li><span>02</span><div><strong>Find each other</strong><p>Use the same network or connect by address.</p></div></li><li><span>03</span><div><strong>Check. Pair. Go.</strong><p>Verify the code on both screens.</p></div></li></ol><button className="text-button" onClick={() => setHelp(true)}>Need a hand? <ArrowRight size={15} /></button></section><div className="private-note"><ShieldCheck size={18} /><span>A direct connection.<br />No account to get in the way.</span></div></aside></div>}

        {page === 'transfers' && <div className="page-content dashboard-grid"><div className="primary-column">{fileQueue.batch && <BatchPanel batch={fileQueue.batch} cancelling={fileQueue.cancelling} onCancel={() => void fileQueue.cancel()} />}<div className="stats-row"><div className="stat-panel"><span className="stat-icon"><ArrowUpRight size={20} /></span><div><strong>{completed.length}</strong><span>Files delivered</span></div></div><div className="stat-panel"><span className="stat-icon lime"><Folder size={20} /></span><div><strong>{readableBytes(completed.reduce((sum, item) => sum + item.totalBytes, 0))}</strong><span>Moved between devices</span></div></div></div><section className="panel transfer-list"><div className="section-heading"><h2>Your transfers</h2><span className="small-muted">{activeCount ? `${activeCount} in progress` : 'All activity'}</span></div>{transfers.length ? [...transfers].reverse().map((transfer) => <TransferRow key={transfer.id} transfer={transfer} peerName={peers.find((peer) => peer.id === transfer.peerId)?.name ?? 'Device'} busy={busy} onCancel={() => void run({ action: 'cancel_transfer', transferId: transfer.id })} />) : <EmptyState icon={<ArrowUpRight size={31} />} title="Ready when you are." description="Send your first file and follow its progress here." />}</section>{data?.receiveDirectory && <div className="receive-location"><Folder size={17} /><span>Received files go to <code>{data.receiveDirectory}</code></span></div>}</div><aside className="secondary-column">{fileCard}<section className="panel info-panel"><ShieldCheck size={23} /><h3>Between you and your device.</h3><p>Files travel through an authenticated, encrypted connection after both devices approve pairing.</p></section></aside></div>}

        {page === 'clipboard' && <div className="page-content dashboard-grid"><section className="panel clipboard-panel"><div className="section-heading"><h2>This device’s clipboard</h2><span className="pill small-pill">ON YOUR TERMS</span></div><p className="muted-text">Read it when you want to share. Nothing is sent automatically.</p>{clipboard === undefined ? <EmptyState icon={<Clipboard size={32} />} title="That thing you just copied." description="Bring your current text clipboard into view, then choose where it goes."><button className="button secondary" disabled={!available || clipboardLoading} onClick={() => void loadClipboard()}>{clipboardLoading ? <LoaderCircle size={17} className="spin" /> : <Clipboard size={17} />}Read clipboard</button></EmptyState> : <><label className="field-label" htmlFor="clipboard-content">Text to share</label><textarea id="clipboard-content" className="clipboard-content" value={clipboard} maxLength={32768} onChange={(event) => setClipboard(event.target.value)} placeholder="Your clipboard is empty. Copy some text or type here." /><div className="clipboard-controls"><button className="text-button" disabled={!available || clipboardLoading} onClick={() => void loadClipboard()}>Read again</button><button className="text-button subtle" onClick={() => setClipboard(undefined)}>Clear from view</button></div>{destinationSelect}<button className="button primary" disabled={!sendAllowed || !shareableText(clipboard)} onClick={() => { if (destination) void run({ action: 'send_text', peerId: destination.id, text: clipboard, kind: 'clipboard' }).then((response) => { if (response) setToast(`Sent to ${destination.name}.`); }); }}><Send size={17} />Send clipboard</button></>}</section><aside className="secondary-column"><section className="panel info-panel"><ShieldCheck size={23} /><h3>A deliberate little shortcut.</h3><p>You choose when to read and send your clipboard. Received text appears in Inbox; copy it to this device when you need it.</p><button className="text-button" onClick={() => setPage('inbox')}>Open inbox <ArrowRight size={15} /></button></section></aside></div>}

        {page === 'inbox' && <div className="page-content"><section className="panel inbox-panel"><div className="section-heading"><h2>From your devices</h2><span className="small-muted">{messages.length} received</span></div>{messages.length ? <div className="message-list">{[...messages].reverse().map((message) => <article className="message-card" key={message.id}><div className="message-heading"><span className="message-icon">{['link', 'url'].includes(message.kind) ? <Link2 size={18} /> : message.kind === 'clipboard' ? <Clipboard size={18} /> : <Send size={18} />}</span><div><strong>{peers.find((peer) => peer.id === message.peerId)?.name ?? 'Trusted device'}</strong><span>{message.kind === 'clipboard' ? 'Clipboard' : ['link', 'url'].includes(message.kind) ? 'Link' : 'Text'} <i>·</i> {new Date(message.receivedAt > 1e12 ? message.receivedAt : message.receivedAt * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span></div><button className="icon-button" disabled={!available} aria-label="Copy received text" onClick={() => void copy(message.text)}><Copy size={17} /></button></div><p>{message.text}</p></article>)}</div> : <EmptyState icon={<ArrowDownLeft size={32} />} title="Something good is on its way." description="Text, links and clipboard shares arrive here. Pair a device, then send something over."><button className="button secondary" onClick={() => openPairing()}><Plus size={17} />Pair a device</button></EmptyState>}</section></div>}

        {page === 'photos' && <div className="page-content dashboard-grid"><section className="panel photos-panel"><div className="photo-scene" aria-hidden="true"><div className="photo-frame back"><span /></div><div className="photo-frame front"><div className="photo-sun" /><div className="photo-hill hill-one" /><div className="photo-hill hill-two" /></div><span className="photo-star"><Sparkles size={26} /></span></div><span className="pill">NEXT CHAPTER</span><h2>Your whole gallery.<br />A little closer.</h2><p>Browse albums, preview photos and choose originals from your other devices. Gallery browsing is in development.</p><div className="photo-feature-list"><span><Image size={17} />Albums & previews</span><span><Folder size={17} />Original downloads</span><span><ShieldCheck size={17} />Access you approve</span></div><span className="small-muted">You can already send individual photos with Quick Send.</span></section><aside className="secondary-column">{fileCard}</aside></div>}

        {page === 'settings' && <div className="page-content settings-grid"><section className="panel settings-panel"><div className="section-heading"><h2>This device</h2><Laptop size={21} className="muted-text" /></div><form onSubmit={(event) => { event.preventDefault(); void run({ action: 'rename_local', name: deviceName.trim() }).then((response) => { if (response) { setDeviceName(''); setToast('Your device name is updated.'); } }); }}><label className="field-label" htmlFor="device-name">Device name</label><div className="input-with-button rename-input"><input id="device-name" placeholder={data?.localDevice.name ?? 'This computer'} value={deviceName} onChange={(event) => setDeviceName(event.target.value)} maxLength={64} disabled={!available} /><button type="submit" disabled={!available || busy || !deviceName.trim()} aria-label="Save device name"><Check size={19} /></button></div><p className="field-help">This is how your other devices see this computer.</p></form><div className="setting-row"><div><strong>Receive folder</strong><p>{data?.receiveDirectory ?? 'Available in the desktop app'}</p></div><Folder size={19} className="muted-text" /></div><div className="setting-row"><div><strong>Local connection port</strong><p>{data ? `Port ${data.localDevice.port} · use this with your computer’s network address` : 'Available in the desktop app'}</p></div><Wifi size={19} className="muted-text" /></div><div className="setting-row"><div><strong>Discovery</strong><p>{available && data?.discoveryRunning ? 'Looking for OneConnect on your local network' : 'Starts with the desktop connection service'}</p></div><Radio size={19} className={available ? 'success-text' : 'muted-text'} /></div></section>
          <section className="panel settings-panel"><div className="section-heading"><h2>Look & feel</h2><Sun size={21} className="muted-text" /></div><p className="muted-text">A little light. A little dark. Your call.</p><div className="theme-options"><button className={`theme-option dark-option ${theme === 'dark' ? 'selected' : ''}`} aria-pressed={theme === 'dark'} onClick={() => setTheme('dark')}><div className="theme-preview"><span /><div><i /><i /><i /></div></div><span><Moon size={16} />Dark{theme === 'dark' && <Check size={16} />}</span></button><button className={`theme-option light-option ${theme === 'light' ? 'selected' : ''}`} aria-pressed={theme === 'light'} onClick={() => setTheme('light')}><div className="theme-preview"><span /><div><i /><i /><i /></div></div><span><Sun size={16} />Light{theme === 'light' && <Check size={16} />}</span></button></div><div className="setting-row"><div><strong>Motion that respects you</strong><p>Animations follow your system’s reduced motion setting.</p></div><Activity size={19} className="muted-text" /></div></section>
          <section className="panel settings-panel security-settings"><div className="section-heading"><h2>Connections & trust</h2><ShieldCheck size={21} className="success-text" /></div><div className="security-notes"><div><ShieldCheck size={20} /><strong>Verified pairing</strong><p>Compare the code on both screens before approving.</p></div><div><Globe2 size={20} /><strong>Across your networks</strong><p>You can enter a Tailscale address when your devices already use Tailscale. Built-in remote connectivity is in development.</p></div><div><Clipboard size={20} /><strong>Clipboard on request</strong><p>Clipboard reads and sends happen only when you ask.</p></div></div></section>
        </div>}
        <footer className="page-footer"><span><span className={`status-dot ${available ? 'online' : ''}`} />{available ? `${onlinePeers.length} online · Local service running` : 'Early access · Desktop app required for connections'}</span><button className="text-button subtle" onClick={() => setHelp(true)}>Made for the space between screens <ArrowUpRight size={12} /></button></footer>
      </main>
    </div>
    {pairing && <PairingDialog data={data} available={available} busy={busy} error={error} initialRequestId={pairingId} run={run} onClose={() => setPairing(false)} />}
    {selectedPeer && <DeviceDetail peer={selectedPeer} localBattery={data?.localBattery} available={available} busy={busy} error={error || fileQueue.error} run={run} filesBusy={fileQueue.busy} onFiles={(peer) => void sendFiles(peer)} onClose={() => setSelectedId(undefined)} onClipboard={() => showPeerClipboard(selectedPeer)} />}
    {help && <Modal title="A little help goes a long way." subtitle="A few things that make connecting easier." onClose={() => setHelp(false)}><div className="help-list"><div><Wifi size={23} /><h3>Start on the same network</h3><p>Open OneConnect on both devices. If they don’t appear nearby, check that your Wi-Fi allows devices to reach each other.</p></div><div><Globe2 size={23} /><h3>Have an address? Use it.</h3><p>Pair a device → Connect by address. Enter the other device’s IP address and port shown in Settings. An existing Tailscale network also works.</p></div><div><ShieldCheck size={23} /><h3>Check before you connect</h3><p>Compare the verification code on both devices and approve on each. Remove a trusted device any time from its device card.</p></div><div><Monitor size={23} /><h3>This is early access</h3><p>This build covers device discovery, verified pairing, text, clipboard sharing and file transfers. Gallery browsing and the remaining device tools are still in development.</p></div></div><div className="shortcut-row"><span><kbd>Ctrl K</kbd> Find a device</span><span><kbd>Ctrl N</kbd> Pair a device</span></div></Modal>}
    {toast && <div className="toast" role="status"><span><Check size={16} /></span>{toast}<button className="icon-button" onClick={() => setToast('')} aria-label="Dismiss notification"><X size={15} /></button></div>}
  </div>;
}
