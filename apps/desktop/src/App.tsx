import { useCallback, useEffect, useMemo, useState } from 'react';
import { ArrowLeft, ArrowRight, BellRing, Check, ClipboardPaste, Coffee, FileUp, FolderUp, HelpCircle, History, Keyboard, LoaderCircle, Monitor, Moon, Plus, Radio, Settings2, ShieldCheck, Sun, Upload, Users, X } from 'lucide-react';
import { DeviceIcon, EmptyState, Modal } from './components';
import GroupPage from './GroupPage';
import Sidebar from './Sidebar';
import type { View } from './Sidebar';
import DevicePage from './DevicePage';
import DeviceSettings from './DeviceSettings';
import Settings from './Settings';
import ClipboardHistory from './ClipboardHistory';
import type { HostSettings } from './Settings';
import CommandPalette from './CommandPalette';
import type { Command } from './CommandPalette';
import { ConnectionHelp, Shortcuts } from './Help';
import { ActivityList } from './Activity';
import type { ActivityHandlers } from './Activity';
import BatchPanel from './BatchPanel';
import PairingDialog from './PairingDialog';
import { activityOf, canQueue, canSend, deviceStatus, friendlyError, readableBytes, shareableText, takesFolders } from './model';
import type { FileBatch, Message, Peer, Snapshot, Transfer } from './model';
import * as service from './service';
import { actionKey, useService } from './use-service';
import { useFileQueue } from './use-file-queue';
import { useWindowMotion } from './use-window-motion';
import { usePreferences, TEXT_SIZES } from './preferences';
import { useAnnouncements } from './use-announcements';
import { t } from './i18n';

const PAIRING = 'add-device';
const RENAME = 'rename_local';
type Dialog = 'pairing' | 'palette' | 'help' | 'shortcuts' | undefined;

function useNarrow() {
  const query = '(max-width: 759px)';
  const [narrow, setNarrow] = useState(() => typeof window.matchMedia === 'function' && window.matchMedia(query).matches);
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const list = window.matchMedia(query);
    const change = () => setNarrow(list.matches);
    list.addEventListener?.('change', change);
    return () => list.removeEventListener?.('change', change);
  }, []);
  return narrow;
}

export default function App() {
  useWindowMotion();
  const state = useService();
  const fileQueue = useFileQueue();
  const { preferences, update } = usePreferences();
  const { data, available, loading, connectionError, run, refresh, pending, errorFor, clearError, setError } = state;
  const narrow = useNarrow();
  const [view, setView] = useState<View>({ kind: 'home' });
  const [dialog, setDialog] = useState<Dialog>();
  const [pairingId, setPairingId] = useState<string>();
  const [pairingPeer, setPairingPeer] = useState<Peer>();
  const [toast, setToast] = useState('');
  const [host, setHost] = useState<Partial<HostSettings>>({});
  const [hostError, setHostError] = useState('');
  const [drop, setDrop] = useState<{ peerId?: string } | null>(null);
  const [pick, setPick] = useState<{ id: string; count: number } | null>(null);
  const announcement = useAnnouncements(data);
  const peers = useMemo(() => data?.peers.filter((peer) => peer.paired) ?? [], [data]);
  const deviceView = view.kind === 'device' ? view : undefined;
  const selected = deviceView ? peers.find((peer) => peer.id === deviceView.id) : undefined;
  const nameOf = useCallback((peer: Peer) => preferences.nicknames[peer.id] || peer.name, [preferences.nicknames]);

  // Wide windows always show a device; narrow ones start from the list.
  useEffect(() => {
    if (view.kind === 'device' && !selected && data) setView({ kind: 'home' });
    if (view.kind === 'group' && data && !data.groups?.some((group) => group.id === view.id)) setView({ kind: 'home' });
    if (view.kind === 'home' && !narrow && peers.length) setView({ kind: 'device', id: (peers.find((peer) => peer.online) ?? peers[0]).id });
  }, [view, selected, data, narrow, peers]);
  useEffect(() => { if (!toast) return; const timer = window.setTimeout(() => setToast(''), 4500); return () => window.clearTimeout(timer); }, [toast]);
  useEffect(() => { if (!service.nativeAvailable) return; Promise.resolve().then(service.hostSettings).then((settings) => setHost(settings ?? {})).catch(() => setHost({})); }, []);

  /** Mark a device's Activity as seen while it is on screen. */
  const entries = useMemo(() => activityOf(data), [data]);
  const unread = useCallback((peerId: string) => {
    const seen = preferences.lastViewed[peerId] ?? 0;
    return entries.filter((entry) => entry.peerId === peerId && entry.incoming && entry.at > seen && entry.at < 8.64e15).length;
  }, [entries, preferences.lastViewed]);
  const viewingId = view.kind === 'device' && !view.settings ? view.id : undefined;
  useEffect(() => {
    if (!viewingId || document.hidden) return;
    const latest = Math.max(0, ...entries.filter((entry) => entry.peerId === viewingId && entry.at < 8.64e15).map((entry) => entry.at));
    if (latest > (preferences.lastViewed[viewingId] ?? 0)) update((current) => ({ lastViewed: { ...current.lastViewed, [viewingId]: latest } }));
  }, [viewingId, entries, preferences.lastViewed, update]);

  const copy = useCallback(async (text: string) => {
    try { await service.writeClipboard(text); setToast(t('toast.copied')); }
    catch (failure) { setToast(friendlyError(failure)); }
  }, []);
  const sendFiles = useCallback(async (peer: Peer, folder = false) => {
    if (!canQueue(available, peer) || fileQueue.busy) return;
    if (await fileQueue.choose(peer.id, folder)) setView({ kind: 'device', id: peer.id });
  }, [available, fileQueue]);
  /** One click: read this PC's clipboard and send it, with no page change. */
  const sendClipboard = useCallback(async (peer: Peer) => {
    const key = `clipboard:${peer.id}`;
    let text: string;
    try { text = await service.readClipboard(); } catch (failure) { setError(key, friendlyError(failure)); setToast(friendlyError(failure)); return; }
    const problem = !text.trim() ? t('clipboard.empty') : !shareableText(text) ? t('clipboard.tooLarge') : '';
    if (problem) { setError(key, problem); setToast(problem); return; }
    const response = await run({ action: 'send_text', peerId: peer.id, text, kind: 'clipboard' }, key);
    if (response) setToast(t('toast.clipboardSent', { device: nameOf(peer) }));
  }, [run, nameOf, setError]);
  const paste = useCallback(async () => {
    try { return await service.readClipboard(); } catch (failure) { setToast(friendlyError(failure)); return ''; }
  }, []);
  const handlers: ActivityHandlers = useMemo(() => ({
    onCancel: (transfer: Transfer) => void run({ action: 'cancel_transfer', transferId: transfer.id }),
    cancelPending: (transfer: Transfer) => pending(actionKey({ action: 'cancel_transfer', transferId: transfer.id })),
    onCopy: (message: Message) => { void copy(message.text); if (message.direction !== 'send') void run({ action: 'mark_opened', messageId: message.id }, `opened:${message.id}`); },
    onOpenLink: (message: Message) => { service.openLink(message.id).then(() => { if (message.direction !== 'send') void run({ action: 'mark_opened', messageId: message.id }, `opened:${message.id}`); }).catch((failure) => setToast(friendlyError(failure))); },
    onOpenFile: (transfer: Transfer, reveal: boolean) => { service.openReceived(transfer.id, reveal).catch((failure) => setToast(friendlyError(failure))); },
  }), [run, pending, copy]);
  function openPairing(id?: string, peer?: Peer) { clearError(PAIRING); setPairingId(id); setPairingPeer(peer); setDialog('pairing'); }
  const rename = useCallback(async (name: string) => {
    const response = await run({ action: 'rename_local', name });
    if (response) setToast(t('toast.nameSaved'));
    return Boolean(response);
  }, [run]);
  const changeHost = useCallback(async (change: Partial<HostSettings>) => {
    setHostError('');
    const before = host;
    setHost((current) => ({ ...current, ...change }));
    try { setHost(await service.setHostSettings(change)); } catch (failure) { setHost(before); setHostError(friendlyError(failure)); }
  }, [host]);
  const zoom = useCallback((direction: 1 | -1 | 0) => {
    update((current) => {
      if (direction === 0) return { textSize: 100 };
      const index = TEXT_SIZES.indexOf(current.textSize as typeof TEXT_SIZES[number]);
      return { textSize: TEXT_SIZES[Math.min(TEXT_SIZES.length - 1, Math.max(0, (index < 0 ? 1 : index) + direction))] };
    });
  }, [update]);

  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      const command = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      if (command && key === 'k') { event.preventDefault(); setDialog('palette'); }
      else if (command && key === 'n') { event.preventDefault(); openPairing(); }
      else if (command && key === ',') { event.preventDefault(); setView({ kind: 'settings' }); }
      else if (command && key === 'o' && selected) { event.preventDefault(); void sendFiles(selected); }
      else if (command && event.shiftKey && key === 'v' && selected) { event.preventDefault(); void sendClipboard(selected); }
      else if (command && /^[1-9]$/.test(event.key) && peers[Number(event.key) - 1]) { event.preventDefault(); setView({ kind: 'device', id: peers[Number(event.key) - 1].id }); }
      else if (command && (event.key === '=' || event.key === '+')) { event.preventDefault(); zoom(1); }
      else if (command && event.key === '-') { event.preventDefault(); zoom(-1); }
      else if (command && event.key === '0') { event.preventDefault(); zoom(0); }
      else if (event.key === 'F1') { event.preventDefault(); setDialog('help'); }
    };
    document.addEventListener('keydown', keydown);
    return () => document.removeEventListener('keydown', keydown);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected, peers, sendFiles, sendClipboard, zoom]);

  // Files dropped from the OS: the target is the device under the pointer, else the open one.
  useEffect(() => service.onDrop((event) => {
    const under = event.x !== undefined && event.y !== undefined ? document.elementFromPoint(event.x, event.y)?.closest<HTMLElement>('[data-peer-id]')?.dataset.peerId : undefined;
    const target = peers.find((peer) => peer.id === (under ?? viewingId));
    if (event.type === 'pick') { if (event.id) setPick({ id: event.id, count: event.count ?? 1 }); return; }
    if (event.type === 'leave') { setDrop(null); return; }
    if (event.type === 'over') { setDrop({ peerId: target?.id }); return; }
    setDrop(null);
    if (!event.id) return;
    if (!target || !canQueue(available, target)) { setToast(target ? t('drop.offline', { device: nameOf(target) }) : t('drop.chooseDevice')); return; }
    service.sendDropped(event.id, target.id).then(() => { void fileQueue.refresh(); setView({ kind: 'device', id: target.id }); }).catch((failure) => setToast(friendlyError(failure)));
  }), [peers, viewingId, available, nameOf, fileQueue]);
  useEffect(() => service.onNavigate((target) => {
    const [kind, id] = target.split('/');
    if (kind === 'device' && id) setView({ kind: 'device', id });
    else if (kind === 'activity') setView({ kind: 'activity' });
    else if (kind === 'settings') setView({ kind: 'settings' });
    else if (kind === 'add') openPairing();
    else if (kind === 'pairing' && id) openPairing(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }), []);

  const commands = useMemo<Command[]>(() => {
    const list: Command[] = [];
    for (const [index, peer] of peers.entries()) {
      const name = nameOf(peer);
      list.push({ id: `open:${peer.id}`, group: t('palette.devices'), label: name, icon: <DeviceIcon type={peer.deviceType} platform={peer.platform} size={16} />, shortcut: index < 9 ? `Ctrl ${index + 1}` : undefined, run: () => setView({ kind: 'device', id: peer.id }) });
      list.push({ id: `files:${peer.id}`, group: t('palette.actions'), label: t('action.sendFilesTo', { device: name }), icon: <FileUp size={16} />, disabled: !canQueue(available, peer) || fileQueue.busy, run: () => void sendFiles(peer) });
      if (takesFolders(peer)) list.push({ id: `folder:${peer.id}`, group: t('palette.actions'), label: t('action.sendFolderTo', { device: name }), icon: <FolderUp size={16} />, disabled: !canQueue(available, peer) || fileQueue.busy, run: () => void sendFiles(peer, true) });
      list.push({ id: `clipboard:${peer.id}`, group: t('palette.actions'), label: t('action.sendClipboardTo', { device: name }), icon: <ClipboardPaste size={16} />, disabled: !canSend(available, peer), run: () => void sendClipboard(peer) });
      list.push({ id: `settings:${peer.id}`, group: t('palette.settings'), label: t('device.settingsNamed', { device: name }), icon: <Settings2 size={16} />, run: () => setView({ kind: 'device', id: peer.id, settings: true }) });
    }
    list.push(
      { id: 'add', group: t('palette.actions'), label: t('action.addDevice'), icon: <Plus size={16} />, shortcut: 'Ctrl N', run: () => openPairing() },
      { id: 'activity', group: t('palette.go'), label: t('nav.activity'), icon: <History size={16} />, run: () => setView({ kind: 'activity' }) },
      { id: 'settings', group: t('palette.go'), label: t('nav.settings'), icon: <Settings2 size={16} />, shortcut: 'Ctrl ,', run: () => setView({ kind: 'settings' }) },
      { id: 'help', group: t('palette.go'), label: t('help.connectionHelp'), icon: <HelpCircle size={16} />, shortcut: 'F1', run: () => setDialog('help') },
      { id: 'shortcuts', group: t('palette.go'), label: t('help.shortcuts'), icon: <Keyboard size={16} />, run: () => setDialog('shortcuts') },
      { id: 'theme-light', group: t('palette.settings'), label: t('palette.themeLight'), icon: <Sun size={16} />, keywords: t('settings.theme'), run: () => update({ theme: 'light' }) },
      { id: 'theme-dark', group: t('palette.settings'), label: t('palette.themeDark'), icon: <Moon size={16} />, keywords: t('settings.theme'), run: () => update({ theme: 'dark' }) },
      { id: 'theme-system', group: t('palette.settings'), label: t('palette.themeSystem'), icon: <Monitor size={16} />, keywords: t('settings.theme'), run: () => update({ theme: 'system' }) },
    );
    return list;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [peers, nameOf, available, fileQueue.busy, sendFiles, sendClipboard, update]);

  const serviceProblem = !available || connectionError;
  const showSidebar = !narrow || view.kind === 'home';
  const showContent = !narrow || view.kind !== 'home';
  const batch = fileQueue.batch;
  const back = narrow ? () => setView({ kind: 'home' }) : undefined;
  const dropTarget = drop ? peers.find((peer) => peer.id === drop.peerId) : undefined;
  // Keep requests reachable when the narrow layout shows only the device list.
  const notices = <>
      {serviceProblem && <div className={`service-banner ${connectionError ? 'has-error' : ''}`} role={connectionError ? 'alert' : 'status'}><span className="banner-icon">{loading ? <LoaderCircle size={18} className="spin" /> : <Radio size={18} />}</span><div><strong>{loading ? t('service.starting') : service.nativeAvailable ? t('service.notResponding') : t('service.preview')}</strong><span>{connectionError || (service.nativeAvailable ? t('service.checking') : t('service.previewHelp'))}</span></div>{service.nativeAvailable && <button className="text-button" onClick={() => void refresh()}>{t('action.retry')} <ArrowRight size={15} /></button>}</div>}
      {(data?.pairingRequests.length ?? 0) > 0 && dialog !== 'pairing' && <div className="request-banner" role="status"><ShieldCheck size={20} aria-hidden="true" /><div><strong>{t('pairing.wantsToConnect', { device: data!.pairingRequests[0].peerName })}</strong><span>{t('pairing.reviewHelp')}</span></div><button className="button small primary" onClick={() => openPairing(data?.pairingRequests[0]?.id)}>{t('action.review')} <ArrowRight size={15} /></button></div>}
      {(data?.actions ?? []).filter((a) => a.incoming).map((action) => { const from = peers.find((peer) => peer.id === action.peerId); const device = from ? nameOf(from) : t('device.fallbackName'); const key = `stop:${action.id}`; return <div className="request-banner" role={action.kind === 'ring' ? 'alert' : 'status'} key={action.id}>{action.kind === 'ring' ? <BellRing size={20} aria-hidden="true" /> : <Coffee size={20} aria-hidden="true" />}<div><strong>{action.kind === 'ring' ? t('banner.ringing', { device }) : t('banner.awake', { device })}</strong></div><button className="button small primary" aria-busy={pending(key) || undefined} onClick={() => void run({ action: 'stop_action', peerId: action.peerId, kind: action.kind }, key)}>{action.kind === 'ring' ? t('action.stop') : t('action.letSleep')}</button></div>; })}
      {data?.guestUntil && <div className="request-banner" role="status">
        <Users size={20} aria-hidden="true" />
        <div><strong>{t('guest.banner', { time: new Date(data.guestUntil * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) })}</strong>
          {errorFor('close_guest_window') && <span className="error-text inline" role="alert">{errorFor('close_guest_window')}</span>}
        </div>
        <button className="button small secondary" disabled={!available || pending('close_guest_window')} onClick={() => void run({ action: 'close_guest_window' })}>{t('guest.stop')}</button>
      </div>}
      {data?.fileOffers?.map(offer => {
        const from = peers.find(peer => peer.id === offer.peerId);
        const key = 'offer:' + offer.id;
        const answer = (accept: boolean) => void run({ action: 'answer_file_offer', offerId: offer.id, accept }, key);
        return <div className="request-banner offer-banner" role="status" key={offer.id}>
          {offer.files ? <FolderUp size={20} aria-hidden="true" /> : <Upload size={20} aria-hidden="true" />}
          <div>
            <strong dir="auto">{offer.guestName
              ? t('offer.guestTitle', { device: offer.guestName, file: offer.fileName })
              : t('offer.title', { device: from ? nameOf(from) : t('device.fallbackName'), file: offer.fileName })}</strong>
            <span>{offer.files ? t('offer.folder', { count: offer.files }) + ' · ' : ''}{t('offer.size', { size: readableBytes(offer.size) })}</span>
            {errorFor(key) && <span className="error-text inline" role="alert">{errorFor(key)}</span>}
          </div>
          <button className="button small secondary" disabled={!available || pending(key)} onClick={() => answer(false)}>{t('offer.decline')}</button>
          <button className="button small primary" disabled={!available || pending(key)} onClick={() => answer(true)}>{t('offer.accept')}</button>
        </div>;
      })}
  </>;
  return <div className={`app-shell ${narrow ? 'narrow' : ''}`}>
    {showContent && <a href="#main-content" className="skip-link">{t('nav.skip')}</a>}
    {showSidebar && <Sidebar notices={!showContent ? notices : undefined} data={data} available={available} view={view} nicknames={preferences.nicknames} unread={unread} filesBusy={fileQueue.busy} renamePending={pending(RENAME)} renameError={errorFor(RENAME)} onRename={rename} onClearRenameError={() => clearError(RENAME)} onSelect={setView} onAdd={(peer) => openPairing(undefined, peer)} onHelp={() => setDialog('help')} onSendFiles={(peer) => void sendFiles(peer)} onSendClipboard={(peer) => void sendClipboard(peer)} onCreateGroup={async (name) => { const response = await run({ action: 'create_group', name, members: [] }, 'group-create'); if (!response?.ok) { setToast(response?.error || t('setup.failed')); return undefined; } return response.result ?? undefined; }} />}
    {showContent && <main id="main-content" className={`content ${selected && !deviceView?.settings ? 'fixed' : ''}`} tabIndex={-1}>
      {notices}
      {fileQueue.error && <p className="queue-error" role="alert">{fileQueue.error}</p>}

      {view.kind === 'home' && (peers.length === 0 ? <section className="empty-devices"><h1>{t('devices.emptyTitle')}</h1><p>{t('devices.emptyBody')}</p><button className="button primary" onClick={() => openPairing()}><Plus size={18} />{t('action.addDevice')}</button><small>{t('devices.emptyNote')}</small></section> : null)}
      {selected && data && !deviceView?.settings && <div data-peer-id={selected.id} className="device-drop-zone">
        {batch && batch.peerId === selected.id && <BatchPanel batch={batch} cancelling={fileQueue.cancelling} onCancel={() => void fileQueue.cancel()} />}
        <DevicePage key={selected.id} peer={{ ...selected, name: nameOf(selected) }} data={data} available={available} service={state} handlers={handlers} filesBusy={fileQueue.busy} onBack={back} onSettings={() => setView({ kind: 'device', id: selected.id, settings: true })} onSendFiles={() => void sendFiles(selected)} onSendFolder={() => void sendFiles(selected, true)} onSendClipboard={() => void sendClipboard(selected)} onPaste={paste} onHelp={() => setDialog('help')} clipboardPending={pending(`clipboard:${selected.id}`)} clipboardError={errorFor(`clipboard:${selected.id}`)} />
      </div>}
      {selected && data && deviceView?.settings && <DeviceSettings key={selected.id} peer={selected} data={data} localBattery={data.localBattery} available={available} service={state} nickname={preferences.nicknames[selected.id] ?? ''} onNickname={(nickname) => update((current) => { const nicknames = { ...current.nicknames }; if (nickname) nicknames[selected.id] = nickname; else delete nicknames[selected.id]; return { nicknames }; })} onBack={() => setView({ kind: 'device', id: selected.id })} onForgotten={() => { setView({ kind: 'home' }); setToast(t('toast.forgotten', { device: selected.name })); }} onCopy={(text) => void copy(text)} />}
      {view.kind === 'group' && data && (() => { const group = data.groups?.find((item) => item.id === view.id); return group ? <GroupPage key={group.id} group={group} data={data} available={available} service={state} nicknames={preferences.nicknames} onBack={back} onDeleted={() => setView({ kind: 'home' })} onPaste={paste} onToast={setToast} /> : null; })()}
      {view.kind === 'activity' && <ActivityView data={data} handlers={handlers} batch={batch} cancelling={fileQueue.cancelling} onCancelBatch={() => void fileQueue.cancel()} onBack={back} onCopy={(text) => void copy(text)} />}
      {view.kind === 'settings' && <>{back && <button className="text-button back-link" onClick={back}><ArrowLeft size={16} />{t('action.backToDevices')}</button>}<Settings data={data} available={available} service={state} preferences={preferences} onPreferences={update} host={host} onHost={(change) => void changeHost(change)} hostError={hostError} onCopy={copy} onOpenReceived={() => service.openReceiveFolder().catch((failure) => setToast(friendlyError(failure)))} onOpenDevice={(peer) => setView({ kind: 'device', id: peer.id, settings: true })} onHelp={() => setDialog('help')} onShortcuts={() => setDialog('shortcuts')} onQuit={() => void service.quitApp().catch((failure) => setToast(friendlyError(failure)))} /></>}
    </main>}
    {drop && <div className="drop-overlay" aria-hidden="true"><Upload size={32} /><strong>{dropTarget ? t('drop.to', { device: nameOf(dropTarget) }) : t('drop.chooseDevice')}</strong></div>}
    {dialog === 'pairing' && <PairingDialog data={data} available={available} error={errorFor(PAIRING)} initialRequestId={pairingId} connectTo={pairingPeer} run={(action, key = PAIRING) => run(action, key)} onClose={() => { clearError(PAIRING); setDialog(undefined); }} />}
    {pick && <Modal title={t('pick.title', { count: pick.count })} onClose={() => setPick(null)}><div className="nearby-list">{peers.some((peer) => canQueue(available, peer)) ? peers.filter((peer) => canQueue(available, peer)).map((peer) => <button key={peer.id} className="nearby-device" onClick={() => { const chosen = pick; setPick(null); service.sendDropped(chosen.id, peer.id).then(() => { void fileQueue.refresh(); setView({ kind: 'device', id: peer.id }); }).catch((failure) => setToast(friendlyError(failure))); }}><span className="device-icon"><DeviceIcon type={peer.deviceType} platform={peer.platform} /></span><span><strong>{nameOf(peer)}</strong><small>{deviceStatus(available, peer)}</small></span><ArrowRight size={18} /></button>) : <p>{t('pick.none')}</p>}</div></Modal>}
    {dialog === 'palette' && <CommandPalette commands={commands} onClose={() => setDialog(undefined)} />}
    {dialog === 'help' && <ConnectionHelp available={available} data={data} onClose={() => setDialog(undefined)} />}
    {dialog === 'shortcuts' && <Shortcuts onClose={() => setDialog(undefined)} />}
    <div className="visually-hidden" role="status" aria-live="polite">{announcement}</div>
    <div className="toast-region" role="status" aria-live="polite">{toast && <div className="toast"><span><Check size={16} /></span>{toast}<button className="icon-button" onClick={() => setToast('')} aria-label={t('action.dismiss')}><X size={15} /></button></div>}</div>
  </div>;
}

function ActivityView({ data, handlers, batch, cancelling, onCancelBatch, onBack, onCopy }: { data?: Snapshot; handlers: ActivityHandlers; batch: FileBatch | null; cancelling: boolean; onCancelBatch: () => void; onBack?: () => void; onCopy: (text: string) => void }) {
  const [filter, setFilter] = useState('all');
  const peers = data?.peers ?? [];
  const entries = activityOf(data, filter === 'all' ? undefined : filter).slice().reverse();
  return <div className="activity-page">
    <header className="page-heading">{onBack && <button className="icon-button back-button" onClick={onBack} aria-label={t('action.backToDevices')}><ArrowLeft size={20} /></button>}<h1>{t('nav.activity')}</h1>
      <label className="source-field"><span>{t('activity.show')}</span><select value={filter} onChange={(event) => setFilter(event.target.value)}><option value="all">{t('activity.allDevices')}</option>{peers.filter((peer) => peer.paired).map((peer) => <option key={peer.id} value={peer.id}>{peer.name}</option>)}</select></label></header>
    {batch && <BatchPanel batch={batch} cancelling={cancelling} onCancel={onCancelBatch} />}
    <ClipboardHistory data={data} onCopy={onCopy} onOpenReceived={(id) => { const transfer = data?.transfers.find((tr) => tr.id === id); if (transfer) handlers.onOpenFile(transfer, false); }} />
    {entries.length ? <ActivityList entries={entries} peers={peers} showPeer handlers={handlers} label={t('nav.activity')} /> : <EmptyState icon={<History size={28} />} title={t('activity.emptyTitle')} description={t('activity.emptyAll')} />}
    {data?.receiveDirectory && <p className="small-muted receive-location">{t('activity.savedTo', { path: data.receiveDirectory })}</p>}
  </div>;
}
