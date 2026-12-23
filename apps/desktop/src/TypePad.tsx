import { useEffect, useRef, useState } from 'react';
import type { ClipboardEvent, KeyboardEvent } from 'react';
import { Keyboard } from 'lucide-react';
import type { Peer, Snapshot } from './model';
import * as service from './service';
import { t } from './i18n';

/** Browser key names → the shared key list (crates/daemon/src/channels.rs KEYS). */
const KEYS: Record<string, string> = {
  Enter: 'enter', Backspace: 'backspace', Delete: 'delete', Escape: 'escape',
  ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down', Home: 'home', End: 'end', PageUp: 'pageUp', PageDown: 'pageDown',
};

/** What a key press sends: a named key, typed text, or nothing (shortcuts stay here). */
export function typedInput(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey'>): { key: 'key'; body: { key: string } } | { key: 'text'; body: { text: string } } | undefined {
  if (event.ctrlKey || event.metaKey || event.altKey) return undefined;
  if (KEYS[event.key]) return { key: 'key', body: { key: KEYS[event.key] } };
  if (Array.from(event.key).length === 1) return { key: 'text', body: { text: event.key } };
  return undefined;
}

/**
 * Type on another device: keys pressed here go to the field selected there.
 * A phone needs the OneConnect keyboard chosen; it says whether it is ready.
 */
export default function TypePad({ peer, data, enabled }: { peer: Peer; data: Snapshot; enabled: boolean }) {
  const [error, setError] = useState('');
  const queue = useRef(Promise.resolve());
  const keyboard = data.channels?.find((c) => c.peerId === peer.id && c.channel === 'input' && c.key === 'keyboard')?.body as { active?: boolean } | undefined;
  const phone = peer.platform === 'android';
  // With its Shizuku helper the phone switches to the OneConnect keyboard by itself.
  const auto = phone && (data.channels?.find((c) => c.peerId === peer.id && c.channel === 'input' && c.key === 'autoKeyboard')?.body as { ready?: boolean } | undefined)?.ready === true;
  const ready = !phone || keyboard?.active === true || auto;
  const active = enabled && ready;
  const owner = useRef(0);
  useEffect(() => {
    setError('');
    return () => { owner.current += 1; };
  }, [peer.id, active]);
  // Keys go one after another, in order, without waiting for the screen.
  function send(key: 'key' | 'text', body: unknown) {
    const generation = owner.current;
    queue.current = queue.current.then(async () => {
      if (generation !== owner.current) return;
      try {
        const response = await service.perform({ action: 'channel_send', peerId: peer.id, channel: 'input', key, body });
        if (generation === owner.current) setError(response.ok ? '' : response.error ?? t('type.failed', { device: peer.name }));
      } catch {
        if (generation === owner.current) setError(t('type.failed', { device: peer.name }));
      }
    });
  }
  function keyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.nativeEvent.isComposing) return;
    const input = typedInput(event);
    if (!input || !active) return;
    event.preventDefault();
    send(input.key, input.body);
  }
  function paste(event: ClipboardEvent<HTMLDivElement>) {
    if (!active) return;
    const text = event.clipboardData.getData('text/plain').slice(0, 500).replace(/[\uD800-\uDBFF]$/, '');
    if (!text) return;
    event.preventDefault();
    send('text', { text });
  }
  if (!ready) return <p className="type-pad-hint small-muted" role="status">
    <Keyboard size={18} aria-hidden="true" /> {t('type.notReady', { device: peer.name })}
  </p>;
  return <section className="type-pad" aria-labelledby={`type-${peer.id}`}>
    <h2 id={`type-${peer.id}`}><Keyboard size={18} aria-hidden="true" /> {t('type.title', { device: peer.name })}</h2>
    <div className="type-pad-area" role="textbox" tabIndex={active ? 0 : -1} aria-disabled={!active || undefined} aria-label={t('type.title', { device: peer.name })} aria-describedby={`type-help-${peer.id}`} onKeyDown={keyDown} onPaste={paste}>
      {t('type.area')}
    </div>
    <p id={`type-help-${peer.id}`} className="small-muted" role="status">{t(auto && keyboard?.active !== true ? 'type.autoReady' : 'type.help', { device: peer.name })}</p>
    {error && <p className="error-text inline" role="alert">{error}</p>}
  </section>;
}
