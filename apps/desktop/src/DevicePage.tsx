import { useEffect, useMemo, useRef, useState } from 'react';
import { Activity as ActivityIcon, ArrowLeft, BellRing, ChevronRight, CirclePlay, ClipboardPaste, Coffee, FileUp, FolderUp, LoaderCircle, Lock, Music2, Pause, Play, RefreshCw, Settings2, SkipBack, SkipForward, Wifi } from 'lucide-react';
import { DeviceArt, EmptyState, QuickAction, Stats, StatusDot, deviceTypeLabel, presenceOf } from './components';
import Composer from './Composer';
import Library from './Library';
import TypePad from './TypePad';
import { PhoneFolders, sharedRoots } from './PhoneFolders';
import RemotePad, { offersRemote } from './RemotePad';
import { CallBar, MessagesPanel, NotificationsPanel, RecentPhotos, VolumeSlider, sharesCalls } from './PhoneShared';
import { ActivityList } from './Activity';
import type { ActivityHandlers } from './Activity';
import { activityOf, canQueue, canSend, currentBattery, deviceStatus, peerAllows, peerSupports, readableBytes, takesFolders } from './model';
import type { ActionKind, Feature, Peer, RemoteMedia, Snapshot } from './model';
import { actionKey } from './use-service';
import type { ServiceState } from './use-service';
import { t } from './i18n';

type Tab = 'activity' | 'control' | 'messages' | 'folders' | 'notifications' | 'files' | 'photos' | 'media';
type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;
interface Props {
  peer: Peer;
  data: Snapshot;
  available: boolean;
  service: Service;
  handlers: ActivityHandlers;
  filesBusy: boolean;
  /** Narrow windows show one pane; Back returns to the device list. */
  onBack?: () => void;
  onSettings: () => void;
  onSendFiles: () => void;
  onSendFolder: () => void;
  onSendClipboard: () => void;
  onPaste: () => Promise<string>;
  onHelp: () => void;
  clipboardPending: boolean;
  clipboardError: string;
}

export default function DevicePage({ peer, data, available, service, handlers, filesBusy, onBack, onSettings, onSendFiles, onSendFolder, onSendClipboard, onPaste, onHelp, clipboardPending, clipboardError }: Props) {
  const [tab, setTab] = useState<Tab>('activity');
  const sendAllowed = canSend(available, peer);
  const presence = presenceOf(available, peer);
  const entries = useMemo(() => activityOf(data, peer.id), [data, peer.id]);
  const media = data.media?.find((item) => item.peerId === peer.id);
  const end = useRef<HTMLDivElement>(null);
  const textKey = (kind: 'text' | 'link') => actionKey({ action: 'send_text', peerId: peer.id, text: '', kind });
  const testKey = actionKey({ action: 'test_connection', peerId: peer.id });
  const offlineReason = !available ? '' : t('device.offlineReason', { device: peer.name });
  /** A tab appears once its feature is allowed; otherwise one short row offers Ask. */
  const allowedTabs: Array<{ id: Tab; feature?: Feature; label: string }> = [
    { id: 'activity', label: t('tab.activity') },
    ...(sharesCalls(peer) ? [{ id: 'messages' as const, feature: 'notifications' as const, label: t('tab.messages') }] : []),
    { id: 'notifications', feature: 'notifications', label: t('tab.notifications') },
    { id: 'files', feature: 'library', label: t('tab.browseFiles') },
    { id: 'photos', feature: 'library', label: t('tab.photos') },
    ...(sharedRoots(data, peer).length ? [{ id: 'folders' as const, feature: 'library' as const, label: t('folders.title') }] : []),
    { id: 'media', feature: 'media', label: t('tab.media') },
    ...(peerAllows(peer, 'input') === true ? [{ id: 'control' as const, feature: 'input' as const, label: t('tab.control') }] : []),
  ];
  const visible = allowedTabs.filter((item) => !item.feature || (peerSupports(peer, item.feature) && peerAllows(peer, item.feature) !== false));
  const missing = (['library', 'media', 'notifications', 'photos', 'status', 'ring', 'lock', 'awake', 'open'] as const).filter((feature) => peerSupports(peer, feature) && peerAllows(peer, feature) === false);
  /** Ring, Lock and Keep awake show once the device can do them and allows this PC. */
  const can = (kind: ActionKind) => peerSupports(peer, kind) && peerAllows(peer, kind) === true;
  const outgoing = (kind: ActionKind) => data.actions?.find((a) => !a.incoming && a.peerId === peer.id && a.kind === kind);
  const ringing = outgoing('ring');
  const awake = outgoing('awake');
  const refused = (data.actions ?? []).find((a) => !a.incoming && a.peerId === peer.id && a.error);
  const actionKeyFor = (kind: ActionKind) => `device-action:${peer.id}:${kind}`;
  const act = (kind: ActionKind, active: boolean) => void service.run({ action: 'request_action', peerId: peer.id, kind, active }, actionKeyFor(kind));
  const actionError = (['ring', 'lock', 'awake'] as const).map((kind) => service.errorFor(actionKeyFor(kind))).find(Boolean);
  useEffect(() => { if (!visible.some((item) => item.id === tab)) setTab('activity'); }, [visible, tab]);
  useEffect(() => { setTab('activity'); }, [peer.id]);
  // Don't scroll past a decision or hide the header on an empty page.
  const hasRequest = Boolean(data.guestUntil || data.fileOffers?.length || data.pairingRequests.length || data.actions?.some(action => action.incoming));
  useEffect(() => {
    if (entries.length && tab === 'activity' && !hasRequest) end.current?.scrollIntoView?.({ block: 'nearest' });
  }, [entries.length, tab, hasRequest]);

  const status = available ? data.statuses?.find((item) => item.peerId === peer.id)?.status : undefined;
  const battery = currentBattery(available, peer);
  return <article className="device-page" aria-labelledby="device-title">
    <header className="device-header">
      {onBack && <button className="icon-button back-button" onClick={onBack} aria-label={t('action.backToDevices')}><ArrowLeft size={20} /></button>}
      <DeviceArt type={peer.deviceType} platform={peer.platform} online={presence === 'connected'} />
      <div className="device-heading">
        <h1 id="device-title">{peer.name}</h1>
        <p className="device-status-line"><StatusDot presence={presence} /><span>{deviceStatus(available, peer)}</span><i>·</i><span>{deviceTypeLabel(peer.deviceType, peer.platform)}</span></p>
      </div>
      <button className="icon-button" onClick={onSettings} aria-label={t('device.settingsNamed', { device: peer.name })}><Settings2 size={20} /></button>
    </header>
    <div className="device-actions">
    <div className="quick-actions" role="toolbar" aria-label={t('device.quickActions')}>
      <QuickAction primary icon={<FileUp size={17} />} label={t('action.sendFiles')} disabled={!canQueue(available, peer) || filesBusy} reason={filesBusy ? t('files.busy') : offlineReason} onClick={onSendFiles} />
      <QuickAction icon={clipboardPending ? <LoaderCircle size={17} className="spin" /> : <ClipboardPaste size={17} />} label={t('action.sendClipboard')} disabled={!sendAllowed} reason={offlineReason} pending={clipboardPending} onClick={onSendClipboard} />
      {takesFolders(peer) && <QuickAction icon={<FolderUp size={17} />} label={t('action.sendFolder')} disabled={!canQueue(available, peer) || filesBusy} reason={filesBusy ? t('files.busy') : offlineReason} onClick={onSendFolder} />}
      <QuickAction icon={service.pending(testKey) ? <LoaderCircle size={17} className="spin" /> : <Wifi size={17} />} label={t('action.testConnection')} disabled={!sendAllowed} reason={offlineReason} pending={service.pending(testKey)} onClick={() => void service.run({ action: 'test_connection', peerId: peer.id })} />
    </div>
    {(can('ring') || can('lock') || can('awake')) && <div className="quick-actions" role="toolbar" aria-label={t('device.remoteActions', { device: peer.name })}>
      {can('ring') && <QuickAction icon={<BellRing size={18} />} label={ringing && !ringing.error ? t('action.stopRinging') : t('action.ring')} disabled={!sendAllowed} reason={offlineReason} pending={service.pending(actionKeyFor('ring'))} onClick={() => act('ring', !(ringing && !ringing.error))} />}
      {can('lock') && <QuickAction icon={<Lock size={18} />} label={t('action.lock')} disabled={!sendAllowed} reason={offlineReason} pending={service.pending(actionKeyFor('lock'))} onClick={() => act('lock', true)} />}
      {can('awake') && <QuickAction icon={<Coffee size={18} />} label={awake && !awake.error ? t('action.letSleep') : t('action.keepAwake')} disabled={!sendAllowed} reason={offlineReason} pending={service.pending(actionKeyFor('awake'))} onClick={() => act('awake', !(awake && !awake.error))} />}
    </div>}
    </div>
    {peerSupports(peer, 'notifications') && peerAllows(peer, 'notifications') === true && <CallBar peer={peer} data={data} available={sendAllowed} service={service} />}
    {(ringing && !ringing.error) && <p className="small-muted" role="status">{t('device.ringing', { device: peer.name })}</p>}
    {(awake && !awake.error) && <p className="small-muted" role="status">{t('device.keepingAwake', { device: peer.name })}</p>}
    {refused?.error && <p className="error-text inline" role="alert">{t('device.actionRefused', { device: peer.name, reason: refused.error })}</p>}
    {(clipboardError || service.errorFor(testKey) || actionError) && <p className="error-text inline" role="alert">{clipboardError || service.errorFor(testKey) || actionError}</p>}
    {visible.length > 1 && <div className="tabs" role="tablist" aria-label={t('device.sections', { device: peer.name })}>{visible.map(({ id, label }) => <button key={id} role="tab" id={`tab-${id}`} aria-controls={`panel-${id}`} aria-selected={tab === id} tabIndex={tab === id ? 0 : -1} className={`tab ${tab === id ? 'active' : ''}`} onClick={() => setTab(id)} onKeyDown={(event) => {
      const index = visible.findIndex((item) => item.id === id);
      const next = event.key === 'ArrowRight' ? visible[(index + 1) % visible.length] : event.key === 'ArrowLeft' ? visible[(index - 1 + visible.length) % visible.length] : undefined;
      if (next) { event.preventDefault(); setTab(next.id); document.getElementById(`tab-${next.id}`)?.focus(); }
    }}>{label}</button>)}</div>}
    <div className="device-body"><div className="device-main">
    {missing.length > 0 && tab === 'activity' && <ul className="missing-features">{missing.map((feature) => {
      const key = actionKey({ action: 'request_grant', peerId: peer.id, feature });
      return <li key={feature}><span>{feature === 'library' ? t('device.noFilesShared', { device: peer.name }) : feature === 'media' ? t('device.noMediaShared', { device: peer.name }) : t('device.notAllowed', { device: peer.name, feature: t(feature === 'ring' ? 'action.ring' : feature === 'lock' ? 'action.lock' : feature === 'open' ? 'action.openLinks' : feature === 'status' ? 'youCan.status' : feature === 'notifications' ? 'youCan.notifications' : feature === 'photos' ? 'youCan.photos' : 'action.keepAwake') })}</span><button className="text-button" disabled={!sendAllowed} aria-busy={service.pending(key) || undefined} onClick={() => void service.run({ action: 'request_grant', peerId: peer.id, feature })}>{t('action.askDevice', { device: peer.name })}</button>{service.errorFor(key) && <span className="error-text inline" role="alert">{service.errorFor(key)}</span>}</li>;
    })}</ul>}

    <section key={tab} id={`panel-${tab}`} role={visible.length > 1 ? 'tabpanel' : undefined} aria-labelledby={visible.length > 1 ? `tab-${tab}` : undefined} className="device-panel">
      {tab === 'activity' && <>
        {!sendAllowed && available && <div className="offline-card" role="status"><h2>{t('offline.title', { device: peer.name })}</h2><ul>
          {peer.presence === 'paused' && <li>{t('offline.paused', { device: peer.name })}</li>}
          <li>{t('offline.running', { device: peer.name })}</li><li>{t('offline.network')}</li></ul>
          <p>{t('files.sendLaterHint')}</p><div className="offline-actions"><button className="button small secondary" onClick={() => void service.run({ action: 'connect', address: peer.address }, `reconnect:${peer.id}`)} disabled={!peer.address} aria-busy={service.pending(`reconnect:${peer.id}`) || undefined}><RefreshCw size={15} />{t('action.tryAgain')}</button><button className="text-button" onClick={onHelp}>{t('action.openConnectionHelp')}</button></div>
          {service.errorFor(`reconnect:${peer.id}`) && <p className="error-text inline" role="alert">{service.errorFor(`reconnect:${peer.id}`)}</p>}
        </div>}
        <div className="thread">{entries.length ? <ActivityList chat entries={entries} peers={data.peers} handlers={handlers} label={t('device.activityWith', { device: peer.name })} /> : <EmptyState icon={<ActivityIcon size={28} />} title={t('activity.emptyTitle')} description={t('activity.emptyDevice', { device: peer.name })} />}<div ref={end} className="thread-end" /></div>
      </>}
      {(tab === 'files' || tab === 'photos') && <Library photos={tab === 'photos'} peer={peer} data={data} available={available} service={service} />}
      {tab === 'folders' && <PhoneFolders peer={peer} data={data} available={sendAllowed} service={service} />}
      {tab === 'messages' && <MessagesPanel peer={peer} data={data} available={sendAllowed} service={service} />}
      {tab === 'notifications' && <NotificationsPanel peer={peer} data={data} available={sendAllowed} service={service} />}
      {tab === 'media' && <><MediaPanel peer={peer} media={media} available={sendAllowed} service={service} /><VolumeSlider peer={peer} data={data} available={sendAllowed} service={service} /></>}
      {tab === 'control' && <>
        <TypePad peer={peer} data={data} enabled={sendAllowed} />
        {offersRemote(peer) && <RemotePad peer={peer} data={data} enabled={sendAllowed} />}
      </>}
    </section>
    {tab === 'activity' && <Composer peer={peer} canSend={canQueue(available, peer)} online={sendAllowed} filesBusy={filesBusy} sending={service.pending(textKey('text')) || service.pending(textKey('link'))} error={service.errorFor(textKey('text')) || service.errorFor(textKey('link'))} onFiles={onSendFiles} onPaste={onPaste} onSend={async (text, kind) => Boolean(await service.run({ action: 'send_text', peerId: peer.id, text, kind }, textKey(kind)))} onOpen={can('open') ? async (url) => Boolean(await service.run({ action: 'open_on_device', peerId: peer.id, url }, textKey('link'))) : undefined} />}
    </div>
    {/* Beside the conversation in a wide window, above it in a narrow one. */}
    <aside className="device-side" aria-label={t('device.overview', { device: peer.name })}>
      <Stats label={t('status.label', { device: peer.name })} items={[
        sendAllowed && peer.rttMs != null && { label: t('stat.response'), value: t('phone.latency', { ms: peer.rttMs }), detail: peer.via === 'tailscale' ? t('stat.tailscale') : peer.via === 'bluetooth' ? t('bluetooth.section') : t('status.wifi') },
        battery && { label: t('phone.battery'), value: t('battery.percent', { level: battery.level }), detail: t(battery.charging ? 'battery.charging' : 'stat.onBattery') },
        status?.storageFree != null && status.storageTotal ? { label: t('stat.storageFree'), value: readableBytes(status.storageFree), detail: t('stat.storageOf', { total: readableBytes(status.storageTotal) }) } : null,
        // Wi‑Fi is already said above; away from it, the signal is what matters.
        status?.network && status.network !== 'wifi' ? { label: t('checks.network'), value: t(`status.${status.network}`), detail: status.signal != null ? t('status.signal', { bars: status.signal }) : undefined } : null,
        status?.ringer ? { label: t('stat.ringer'), value: t(`status.${status.ringer}`) } : null,
      ]} />
      {sendAllowed && media && tab !== 'media' && peerAllows(peer, 'media') !== false && <section className="side-card"><h2>{t('media.nowPlaying')}</h2><button className="now-playing" onClick={() => setTab('media')}><Music2 size={18} aria-hidden="true" /><span><strong>{media.status.title || t('media.untitled')}</strong>{media.status.artist && <small>{media.status.artist}</small>}</span><ChevronRight size={16} aria-hidden="true" /></button></section>}
      <RecentPhotos peer={peer} data={data} available={sendAllowed} service={service} />
    </aside></div>
  </article>;
}

function MediaPanel({ peer, media, available, service }: { peer: Peer; media?: RemoteMedia; available: boolean; service: Service }) {
  const key = actionKey({ action: 'media_command', peerId: peer.id, sessionId: '', command: '', positionMs: 0 });
  if (!media) return <EmptyState icon={<CirclePlay size={28} />} title={t('media.nothingTitle')} description={t('media.nothing', { device: peer.name })} />;
  const { status } = media;
  const command = (name: string) => service.run({ action: 'media_command', peerId: peer.id, sessionId: status.sessionId, command: name, positionMs: status.positionMs });
  const can = (name: string) => available && status.actions.includes(name);
  return <div className="media-panel">
    <div className="media-now"><span className="eyebrow">{t('media.nowPlaying')}</span><strong>{status.title || t('media.untitled')}</strong>{status.artist && <span>{status.artist}</span>}</div>
    <div className="media-controls" role="group" aria-label={t('media.controls', { device: peer.name })}>
      <button className="icon-button round" disabled={!can('previous')} aria-label={t('media.previous')} onClick={() => void command('previous')}><SkipBack size={18} /></button>
      {status.playing ? <button className="icon-button round primary" disabled={!can('pause')} aria-label={t('media.pause')} aria-busy={service.pending(key) || undefined} onClick={() => void command('pause')}><Pause size={20} /></button>
        : <button className="icon-button round primary" disabled={!can('play')} aria-label={t('media.play')} aria-busy={service.pending(key) || undefined} onClick={() => void command('play')}><Play size={20} /></button>}
      <button className="icon-button round" disabled={!can('next')} aria-label={t('media.next')} onClick={() => void command('next')}><SkipForward size={18} /></button>
    </div>
    {(media.error || service.errorFor(key)) && <p className="error-text inline" role="alert">{media.error || service.errorFor(key)}</p>}
  </div>;
}
