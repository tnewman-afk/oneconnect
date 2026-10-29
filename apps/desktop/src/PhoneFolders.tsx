import { useEffect, useState } from 'react';
import { ArrowUp, FileText, Folder, LoaderCircle } from 'lucide-react';
import DownloadButton from './DownloadButton';
import { EmptyState } from './components';
import { channelState, readableBytes } from './model';
import type { Peer, Snapshot } from './model';
import type { ServiceState } from './use-service';
import { t } from './i18n';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;
interface Root { id: string; name: string }
interface Listing { request: string; root: string; path: string; entries: { name: string; dir: boolean; size: number }[]; error?: string }

/** Folders a phone shares (4.13); the phone answers each listing as channel state under our request id. */
export const sharedRoots = (data: Snapshot, peer: Peer) => channelState<{ items: Root[] }>(data, peer.id, 'folders', 'roots')?.items ?? [];

export function PhoneFolders({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const roots = sharedRoots(data, peer);
  const [root, setRoot] = useState<Root>();
  const [path, setPath] = useState('');
  const [request, setRequest] = useState('');
  const [timedOut, setTimedOut] = useState(false);
  useEffect(() => { setRoot(undefined); setPath(''); }, [peer.id]);
  useEffect(() => {
    if (!root || !available) return;
    const id = crypto.randomUUID();
    setRequest(id);
    setTimedOut(false);
    void service.run({ action: 'channel_send', peerId: peer.id, channel: 'folders', key: 'list', body: { request: id, root: root.id, path } }, `folders:${peer.id}`);
    const timer = setTimeout(() => setTimedOut(true), 10_000);
    return () => clearTimeout(timer);
  }, [root, path, available, peer.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const listing = request ? channelState<Listing>(data, peer.id, 'folders', `listing:${request}`) : undefined;
  if (!roots.length) return <EmptyState icon={<Folder size={28} />} title={t('folders.title')} description={t('folders.none', { device: peer.name })} />;
  const up = () => { if (!path) setRoot(undefined); else setPath(path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : ''); };
  return <section className="folder-browser" aria-label={t('folders.title')}>
    {root && <div className="folder-path"><button className="button small secondary" onClick={up}><ArrowUp size={15} />{t('folders.up')}</button><strong>{root.name}{path ? `/${path}` : ''}</strong></div>}
    {!root ? <ul className="folder-list">{roots.map((r) => <li key={r.id}><button className="folder-row" disabled={!available} onClick={() => { setRoot(r); setPath(''); }}><Folder size={18} aria-hidden="true" />{r.name}</button></li>)}</ul>
      : !listing ? (timedOut ? <p className="error-text inline" role="alert">{t('device.offlineReason', { device: peer.name })}</p> : <p className="small-muted" role="status"><LoaderCircle size={15} className="spin" /> {t('folders.loading')}</p>)
      : listing.error ? <p className="error-text inline" role="alert">{listing.error}</p>
      : !listing.entries.length ? <p className="small-muted">{t('folders.empty')}</p>
      : <ul className="folder-list">{listing.entries.map((entry) => {
        const full = path ? `${path}/${entry.name}` : entry.name;
        return <li key={entry.name}>{entry.dir
          ? <button className="folder-row" disabled={!available} onClick={() => setPath(full)}><Folder size={18} aria-hidden="true" />{entry.name}</button>
          : <div className="folder-row file"><FileText size={18} aria-hidden="true" /><span className="grow">{entry.name}</span><span className="small-muted">{readableBytes(entry.size)}</span>
            <DownloadButton peer={peer} data={data} fileName={entry.name} label={t('folders.download', { name: entry.name })} disabled={!available}
              start={async () => Boolean((await service.run({ action: 'channel_send', peerId: peer.id, channel: 'folders', key: 'get', body: { root: root.id, path: full } }, `folders:${peer.id}`))?.ok)} /></div>}</li>;
      })}</ul>}
    {service.errorFor(`folders:${peer.id}`) && <p className="error-text inline" role="alert">{service.errorFor(`folders:${peer.id}`)}</p>}
  </section>;
}
