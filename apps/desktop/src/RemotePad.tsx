import { useRef, useState } from 'react';
import type { MouseEvent, ReactNode, WheelEvent } from 'react';
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Bell, Circle, CornerUpLeft, House, Layers, Pause, SkipBack, SkipForward, Tv, Volume1, Volume2 } from 'lucide-react';
import type { Peer, Snapshot } from './model';
import type { PlainKey } from './i18n';
import * as service from './service';
import { t } from './i18n';

/** Whether a device offers remote control (4.5): a phone or TV with the OneConnect accessibility service. */
export const offersRemote = (peer: Peer) => Boolean(peer.capabilities?.['input.remote']);

const BUTTONS: Array<[string, PlainKey, ReactNode]> = [
  ['back', 'remote.back', <CornerUpLeft size={18} key="i" />],
  ['homeScreen', 'remote.home', <House size={18} key="i" />],
  ['recents', 'remote.recents', <Layers size={18} key="i" />],
  ['notifications', 'remote.notifications', <Bell size={18} key="i" />],
];
const MEDIA: Array<[string, PlainKey, ReactNode]> = [
  ['previousTrack', 'remote.previous', <SkipBack size={18} key="i" />],
  ['playPause', 'remote.playPause', <Pause size={18} key="i" />],
  ['nextTrack', 'remote.next', <SkipForward size={18} key="i" />],
  ['volumeDown', 'remote.volumeDown', <Volume1 size={18} key="i" />],
  ['volumeUp', 'remote.volumeUp', <Volume2 size={18} key="i" />],
];
const ARROWS: Record<string, string> = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', Enter: 'enter', Backspace: 'back', Escape: 'back' };

/**
 * A TV-style remote for a phone or tablet: D-pad, Back, Home and Recents,
 * media keys, and a touch area where a click taps that spot and the wheel scrolls.
 */
export default function RemotePad({ peer, data, enabled }: { peer: Peer; data: Snapshot; enabled: boolean }) {
  const [error, setError] = useState('');
  const queue = useRef(Promise.resolve());
  const remote = data.channels?.find((c) => c.peerId === peer.id && c.channel === 'input' && c.key === 'remote')?.body as { ready?: boolean } | undefined;
  const ready = remote?.ready === true;
  // Presses go in order, one after another.
  function send(key: string, body: unknown) {
    if (!enabled) return;
    queue.current = queue.current.then(() => service.perform({ action: 'channel_send', peerId: peer.id, channel: 'input', key, body }))
      .then((response) => setError(response.ok ? '' : response.error ?? t('type.failed', { device: peer.name })))
      .catch(() => setError(t('type.failed', { device: peer.name })));
  }
  const press = (name: string) => send('key', { key: name });
  const button = ([name, label, icon]: [string, PlainKey, ReactNode]) => <button key={name} className="icon-button remote-button" disabled={!enabled} aria-label={t(label)} title={t(label)} onClick={() => press(name)}>{icon}</button>;
  function tap(event: MouseEvent<HTMLDivElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    send('tap', { x: Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)), y: Math.min(1, Math.max(0, (event.clientY - box.top) / box.height)) });
  }
  function wheel(event: WheelEvent<HTMLDivElement>) {
    send('scroll', { dx: Math.round(event.deltaX), dy: Math.round(event.deltaY) });
  }
  return <section className="remote-pad" aria-labelledby={`remote-${peer.id}`} onKeyDown={(event) => {
    const key = ARROWS[event.key];
    if (!key || (event.target as HTMLElement).closest('input, textarea')) return;
    event.preventDefault();
    press(key);
  }}>
    <h2 id={`remote-${peer.id}`}><Tv size={18} aria-hidden="true" /> {t('remote.title')}</h2>
    {!ready && <p className="warning-text" role="status">{t('remote.notReady', { device: peer.name })}</p>}
    <div className="remote-layout">
      <div className="remote-dpad" role="group" aria-label={t('remote.title')}>
        <span />{button(['up', 'remote.up', <ArrowUp size={18} key="i" />])}<span />
        {button(['left', 'remote.left', <ArrowLeft size={18} key="i" />])}{button(['enter', 'remote.ok', <Circle size={18} key="i" />])}{button(['right', 'remote.right', <ArrowRight size={18} key="i" />])}
        <span />{button(['down', 'remote.down', <ArrowDown size={18} key="i" />])}<span />
      </div>
      <div className="remote-side"><div className="remote-row">{BUTTONS.map(button)}</div><div className="remote-row">{MEDIA.map(button)}</div></div>
      <div className="remote-surface" role="button" tabIndex={enabled ? 0 : -1} aria-disabled={!enabled || undefined} aria-label={t('remote.surface', { device: peer.name })} onClick={tap} onWheel={wheel} />
    </div>
    {error && <p className="error-text inline" role="alert">{error}</p>}
  </section>;
}
