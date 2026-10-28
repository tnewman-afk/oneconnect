import { useState } from 'react';
import { BellOff, Download, Send, Volume2, VolumeX, X } from 'lucide-react';
import { EmptyState } from './components';
import { channelState } from './model';
import type { Action, Peer, Snapshot } from './model';
import type { ServiceState } from './use-service';
import { t } from './i18n';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;

interface PhoneNotification { app: string; appName: string; title: string; text: string; time: number; actions: { index: number; title: string; reply: boolean }[] }
interface RecentPhoto { id: number; name: string; size: number; taken: number; thumb: string }

const send = (peer: Peer, channel: 'volume' | 'notifications' | 'photos', key: string, body: unknown): Action => ({ action: 'channel_send', peerId: peer.id, channel, key, body });

/** The phone's notifications, newest first, with reply, actions and Dismiss. */
export function NotificationsPanel({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const items = (data.channels ?? []).filter((s) => s.peerId === peer.id && s.channel === 'notifications')
    .map((s) => ({ key: s.key, note: s.body as PhoneNotification }))
    .sort((a, b) => b.note.time - a.note.time);
  if (!items.length) return <EmptyState icon={<BellOff size={28} />} title={t('tab.notifications')} description={t('notifications.none', { device: peer.name })} />;
  return <ul className="notification-list">{items.map(({ key, note }) => <Notification key={key} id={key} note={note} peer={peer} available={available} service={service} />)}</ul>;
}

function Notification({ id, note, peer, available, service }: { id: string; note: PhoneNotification; peer: Peer; available: boolean; service: Service }) {
  const [reply, setReply] = useState('');
  const replyAction = note.actions.find((a) => a.reply);
  const errorKey = `notification:${peer.id}:${id}`;
  const run = (action: Action) => service.run(action, errorKey);
  return <li className="notification-card">
    <div className="notification-head"><span className="eyebrow">{note.appName}</span><time dateTime={new Date(note.time * 1000).toISOString()}>{new Date(note.time * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}</time>
      <button className="icon-button" disabled={!available} aria-label={t('notifications.mute', { app: note.appName })} title={t('notifications.mute', { app: note.appName })} onClick={() => void run(send(peer, 'notifications', 'mute', { app: note.app }))}><BellOff size={15} /></button>
      <button className="icon-button" disabled={!available} aria-label={`${t('notifications.dismiss')}: ${note.title}`} onClick={() => void run(send(peer, 'notifications', 'dismiss', { key: id }))}><X size={16} /></button></div>
    {note.title && <strong>{note.title}</strong>}
    {note.text && <p>{note.text}</p>}
    {note.actions.some((a) => !a.reply) && <div className="notification-actions">{note.actions.filter((a) => !a.reply).map((a) => <button key={a.index} className="button small secondary" disabled={!available} onClick={() => void run(send(peer, 'notifications', 'action', { key: id, index: a.index }))}>{a.title}</button>)}</div>}
    {replyAction && <form className="notification-reply" onSubmit={(event) => { event.preventDefault(); if (!reply.trim()) return; void run(send(peer, 'notifications', 'reply', { key: id, index: replyAction.index, text: reply.trim() })).then((ok) => { if (ok) setReply(''); }); }}>
      <label className="grow"><span className="visually-hidden">{t('notifications.replyTo', { title: note.title || note.appName })}</span><input value={reply} maxLength={2000} placeholder={replyAction.title || t('notifications.reply')} disabled={!available} onChange={(event) => setReply(event.target.value)} /></label>
      <button type="submit" className="icon-button" disabled={!available || !reply.trim()} aria-label={t('notifications.send')}><Send size={16} /></button>
    </form>}
    {service.errorFor(errorKey) && <p className="error-text inline" role="alert">{service.errorFor(errorKey)}</p>}
  </li>;
}

/** A device's volume and mute, for one that lets this PC control its media. */
export function VolumeSlider({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const volume = channelState<{ level: number; muted: boolean }>(data, peer.id, 'volume', 'output');
  const [dragging, setDragging] = useState<number>();
  if (!volume) return null;
  const level = dragging ?? volume.level;
  const commit = () => { if (dragging != null) void service.run(send(peer, 'volume', 'set', { level: dragging }), `volume:${peer.id}`); setDragging(undefined); };
  return <div className="volume-row">
    <button className="icon-button" disabled={!available} aria-label={t(volume.muted ? 'volume.unmute' : 'volume.mute')} onClick={() => void service.run(send(peer, 'volume', 'set', { muted: !volume.muted }), `volume:${peer.id}`)}>{volume.muted ? <VolumeX size={18} /> : <Volume2 size={18} />}</button>
    <input type="range" min={0} max={100} value={level} disabled={!available} aria-label={t('volume.label')} aria-valuetext={t('volume.level', { level })} onChange={(event) => setDragging(Number(event.target.value))} onPointerUp={commit} onKeyUp={commit} onBlur={commit} />
    <span className="volume-value" aria-hidden="true">{level}%</span>
  </div>;
}

/** The phone's newest photos; one click copies a photo to this PC. */
export function RecentPhotos({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const photos = (data.channels ?? []).filter((s) => s.peerId === peer.id && s.channel === 'photos' && s.key.startsWith('recent:'))
    .map((s) => s.body as RecentPhoto).sort((a, b) => b.taken - a.taken);
  if (!photos.length) return null;
  return <section className="recent-photos" aria-labelledby={`recent-${peer.id}`}><h2 id={`recent-${peer.id}`} className="eyebrow">{t('photos.recent')}</h2>
    <ul>{photos.map((photo) => <li key={photo.id}><button className="recent-photo" disabled={!available} aria-label={t('photos.copy', { name: photo.name })} title={t('photos.copy', { name: photo.name })} onClick={() => void service.run(send(peer, 'photos', 'get', { id: photo.id }), `photo:${peer.id}`)}>
      <img src={`data:image/jpeg;base64,${photo.thumb}`} alt="" /><Download size={14} className="recent-photo-badge" aria-hidden="true" /></button></li>)}</ul>
    {service.errorFor(`photo:${peer.id}`) && <p className="error-text inline" role="alert">{service.errorFor(`photo:${peer.id}`)}</p>}
  </section>;
}
