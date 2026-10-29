import { useState } from 'react';
import { BellOff, Check, Download, Image, MessagesSquare, Phone, PhoneOff, Send, Volume2, VolumeX, X } from 'lucide-react';
import { EmptyState } from './components';
import { channelState, progressOf } from './model';
import { downloadOf } from './DownloadButton';
import * as native from './service';
import type { Action, Peer, Snapshot } from './model';
import type { ServiceState } from './use-service';
import { t } from './i18n';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;

interface PhoneNotification {
  app: string; appName: string; title: string; text: string; time: number; actions: { index: number; title: string; reply: boolean }[];
  /** Calls and conversations, from phones that list `notifications.calls`. */
  kind?: 'call' | 'missedCall' | 'message'; person?: string; callType?: 'incoming' | 'ongoing';
  conversation?: string; group?: boolean; messages?: { from?: string | null; text: string; time: number; image?: boolean }[];
}
interface RecentPhoto { id: number; name: string; size: number; taken: number; thumb: string }

const send = (peer: Peer, channel: 'volume' | 'notifications' | 'photos', key: string, body: unknown): Action => ({ action: 'channel_send', peerId: peer.id, channel, key, body });

const phoneNotes = (data: Snapshot, peer: Peer) => (data.channels ?? []).filter((s) => s.peerId === peer.id && s.channel === 'notifications')
  .map((s) => ({ key: s.key, note: s.body as PhoneNotification }))
  .sort((a, b) => b.note.time - a.note.time);
/** Whether the phone describes its calls and conversations, so they get their own places. */
export const sharesCalls = (peer: Peer) => Boolean(peer.capabilities?.['notifications.calls']);
const caller = (note: PhoneNotification) => note.person || note.title || t('calls.unknown');

/** The phone's notifications, newest first, with reply, actions and Dismiss. Conversations and calls have their own places. */
export function NotificationsPanel({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const items = phoneNotes(data, peer).filter(({ note }) => note.kind !== 'message' && note.kind !== 'call');
  if (!items.length) return <EmptyState icon={<BellOff size={28} />} title={t('tab.notifications')} description={t('notifications.none', { device: peer.name })} />;
  return <ul className="notification-list">{items.map(({ key, note }) => <Notification key={key} id={key} note={note} peer={peer} available={available} service={service} />)}</ul>;
}

function Notification({ id, note, peer, available, service }: { id: string; note: PhoneNotification; peer: Peer; available: boolean; service: Service }) {
  const replyAction = note.actions.find((a) => a.reply);
  const errorKey = `notification:${peer.id}:${id}`;
  const run = (action: Action) => service.run(action, errorKey);
  return <li className="notification-card">
    <div className="notification-head"><span className="eyebrow">{note.appName}</span><time dateTime={new Date(note.time * 1000).toISOString()}>{new Date(note.time * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}</time>
      <button className="icon-button" disabled={!available} aria-label={t('notifications.mute', { app: note.appName })} title={t('notifications.mute', { app: note.appName })} onClick={() => void run(send(peer, 'notifications', 'mute', { app: note.app }))}><BellOff size={15} /></button>
      <button className="icon-button" disabled={!available} aria-label={`${t('notifications.dismiss')}: ${note.title}`} onClick={() => void run(send(peer, 'notifications', 'dismiss', { key: id }))}><X size={16} /></button></div>
    {note.kind === 'missedCall' ? <strong><PhoneOff size={15} aria-hidden="true" /> {t('calls.missed', { caller: caller(note) })}</strong> : note.title && <strong>{note.title}</strong>}
    {note.text && note.kind !== 'missedCall' && <p>{note.text}</p>}
    {note.actions.some((a) => !a.reply) && <div className="notification-actions">{note.actions.filter((a) => !a.reply).map((a) => <button key={a.index} className="button small secondary" disabled={!available} onClick={() => void run(send(peer, 'notifications', 'action', { key: id, index: a.index }))}>{a.title}</button>)}</div>}
    {replyAction && <ReplyForm id={id} index={replyAction.index} placeholder={replyAction.title} label={note.title || note.appName} available={available} run={run} peer={peer} />}
    {service.errorFor(errorKey) && <p className="error-text inline" role="alert">{service.errorFor(errorKey)}</p>}
  </li>;
}

/** Answers through the notification's own reply action, as the messaging app on the phone would. */
function ReplyForm({ id, index, placeholder, label, available, run, peer }: { id: string; index: number; placeholder: string; label: string; available: boolean; run: (action: Action) => Promise<unknown>; peer: Peer }) {
  const [reply, setReply] = useState('');
  return <form className="notification-reply" onSubmit={(event) => { event.preventDefault(); if (!reply.trim()) return; void run(send(peer, 'notifications', 'reply', { key: id, index, text: reply.trim() })).then((ok) => { if (ok) setReply(''); }); }}>
    <label className="grow"><span className="visually-hidden">{t('notifications.replyTo', { title: label })}</span><input value={reply} maxLength={2000} placeholder={placeholder || t('notifications.reply')} disabled={!available} onChange={(event) => setReply(event.target.value)} /></label>
    <button type="submit" className="icon-button" disabled={!available || !reply.trim()} aria-label={t('notifications.send')}><Send size={16} /></button>
  </form>;
}

/** Texts and chats waiting on the phone, one card per conversation, newest first, each with a reply box. */
export function MessagesPanel({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const items = phoneNotes(data, peer).filter(({ note }) => note.kind === 'message');
  if (!items.length) return <EmptyState icon={<MessagesSquare size={28} />} title={t('tab.messages')} description={t('messages.none', { device: peer.name })} />;
  return <ul className="notification-list">{items.map(({ key, note }) => <Conversation key={key} id={key} note={note} peer={peer} available={available} service={service} />)}</ul>;
}

function Conversation({ id, note, peer, available, service }: { id: string; note: PhoneNotification; peer: Peer; available: boolean; service: Service }) {
  const name = note.conversation || note.person || note.title || note.appName;
  const errorKey = `notification:${peer.id}:${id}`;
  const run = (action: Action) => service.run(action, errorKey);
  const replyAction = note.actions.find((a) => a.reply);
  const messages = note.messages?.length ? note.messages : [{ from: note.person || note.title, text: note.text, time: note.time, image: false }];
  return <li className="notification-card conversation" aria-label={t('messages.conversation', { name })}>
    <div className="notification-head"><span className="eyebrow">{note.appName}</span><time dateTime={new Date(note.time * 1000).toISOString()}>{new Date(note.time * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}</time>
      <button className="icon-button" disabled={!available} aria-label={`${t('notifications.dismiss')}: ${name}`} onClick={() => void run(send(peer, 'notifications', 'dismiss', { key: id }))}><X size={16} /></button></div>
    <strong>{name}</strong>
    <ol className="message-list">{messages.map((m, i) => <li key={i} className={m.from == null ? 'mine' : undefined}>
      {(note.group || m.from == null) && <span className="message-from">{m.from ?? t('messages.you')}</span>}
      {m.image && <span className="message-image"><Image size={14} aria-hidden="true" /> {t('messages.image')}</span>}
      {m.text && <span>{m.text}</span>}
    </li>)}</ol>
    {replyAction && <ReplyForm id={id} index={replyAction.index} placeholder={replyAction.title} label={name} available={available} run={run} peer={peer} />}
    {service.errorFor(errorKey) && <p className="error-text inline" role="alert">{service.errorFor(errorKey)}</p>}
  </li>;
}

/** A call on the phone: who it is, the dialer's own buttons (Answer, Decline, Hang up) and Silence while it rings. */
export function CallBar({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const call = phoneNotes(data, peer).find(({ note }) => note.kind === 'call');
  if (!call) return null;
  const { key, note } = call;
  const incoming = note.callType !== 'ongoing';
  const errorKey = `call:${peer.id}`;
  const run = (action: Action) => void service.run(action, errorKey);
  return <div className="call-bar" role="status">
    <Phone size={18} aria-hidden="true" />
    <strong className="grow">{t(incoming ? 'calls.incoming' : 'calls.ongoing', { caller: caller(note) })}</strong>
    {note.actions.filter((a) => !a.reply).map((a) => <button key={a.index} className="button small secondary" disabled={!available} onClick={() => run(send(peer, 'notifications', 'action', { key, index: a.index }))}>{a.title}</button>)}
    {incoming && sharesCalls(peer) && <button className="button small secondary" disabled={!available} onClick={() => run(send(peer, 'notifications', 'silence', {}))}><VolumeX size={15} />{t('calls.silence')}</button>}
    {service.errorFor(errorKey) && <p className="error-text inline" role="alert">{service.errorFor(errorKey)}</p>}
  </div>;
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

/** One recent photo: a click copies it here, and the thumbnail fills as it arrives. */
function RecentPhoto({ photo, peer, data, available, service }: { photo: RecentPhoto; peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const [since, setSince] = useState<number>();
  const transfer = since === undefined ? undefined : downloadOf(data, peer.id, photo.name, since);
  const done = transfer?.status === 'complete';
  const percent = done ? 100 : transfer ? Math.round(progressOf(transfer)) : 0;
  const active = since !== undefined && !done && !['failed', 'cancelled'].includes(transfer?.status ?? '');
  async function click() {
    if (done && transfer) { void native.openReceived(transfer.id, false).catch(() => undefined); return; }
    if (active) return;
    setSince(Math.floor(Date.now() / 1000) - 2);
    if (!(await service.run(send(peer, 'photos', 'get', { id: photo.id }), `photo:${peer.id}`))?.ok) setSince(undefined);
  }
  return <button className={`recent-photo ${active ? 'receiving' : ''} ${done ? 'done' : ''}`} disabled={!available && !done} aria-busy={active || undefined}
    aria-label={done ? t('activity.openNamed', { file: photo.name }) : active ? `${t('transfer.percent', { percent })}: ${photo.name}` : t('photos.copy', { name: photo.name })}
    title={done ? t('activity.openNamed', { file: photo.name }) : t('photos.copy', { name: photo.name })} style={{ '--progress': `${percent}%` } as React.CSSProperties} onClick={() => void click()}>
    <img src={`data:image/jpeg;base64,${photo.thumb}`} alt="" />
    {active ? <span className="recent-photo-progress" aria-hidden="true">{percent}%</span>
      : done ? <Check size={14} className="recent-photo-badge done" aria-hidden="true" />
      : <Download size={14} className="recent-photo-badge" aria-hidden="true" />}
  </button>;
}

/** The phone's newest photos; one click copies a photo to this PC. */
export function RecentPhotos({ peer, data, available, service }: { peer: Peer; data: Snapshot; available: boolean; service: Service }) {
  const photos = (data.channels ?? []).filter((s) => s.peerId === peer.id && s.channel === 'photos' && s.key.startsWith('recent:'))
    .map((s) => s.body as RecentPhoto).sort((a, b) => b.taken - a.taken);
  if (!photos.length) return null;
  return <section className="recent-photos" aria-labelledby={`recent-${peer.id}`}><h2 id={`recent-${peer.id}`} className="eyebrow">{t('photos.recent')}</h2>
    <ul>{photos.map((photo) => <li key={photo.id}><RecentPhoto photo={photo} peer={peer} data={data} available={available} service={service} /></li>)}</ul>
    {service.errorFor(`photo:${peer.id}`) && <p className="error-text inline" role="alert">{service.errorFor(`photo:${peer.id}`)}</p>}
  </section>;
}
