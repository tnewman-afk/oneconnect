import { useRef, useState } from 'react';
import type { ClipboardEvent, KeyboardEvent } from 'react';
import { Keyboard } from 'lucide-react';
import type { Peer, Snapshot } from './model';
import * as service from './service';
import { t } from './i18n';

/** Browser key names → the shared key list (crates/daemon/src/channels.rs KEYS). */
const KEYS: Record<string, string> = {
  Enter: 'enter', Backspace: 'backspace', Delete: 'delete', Escape: 'escape', Tab: 'tab',
  ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down', Home: 'home', End: 'end', PageUp: 'pageUp', PageDown: 'pageDown',
};

/** What a key press sends: a named key, typed text, or nothing (shortcuts stay here). */
export function typedInput(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey'>): { key: 'key'; body: { key: string } } | { key: 'text'; body: { text: string } } | undefined {
  if (event.ctrlKey || event.metaKey || event.altKey) return undefined;
  if (KEYS[event.key]) return { key: 'key', body: { key: KEYS[event.key] } };
  if (event.key.length === 1) return { key: 'text', body: { text: event.key } };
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
  const ready = !phone || keyboard?.active === true;
  // Keys go one after another, in order, without waiting for the screen.
  function send(key: 'key' | 'text', body: unknown) {
    queue.current = queue.current.then(() => service.perform({ action: 'channel_send', peerId: peer.id, channel: 'input', key, body }))
      .then((response) => setError(response.ok ? '' : response.error ?? t('type.failed', { device: peer.name })))
      .catch(() => setError(t('type.failed', { device: peer.name })));
  }
  function keyDown(event: KeyboardEvent<HTMLDivElement>) {
    const input = typedInput(event);
    if (!input || !enabled) return;
    event.preventDefault();
    send(input.key, input.body);
  }
  function paste(event: ClipboardEvent<HTMLDivElement>) {
    const text = event.clipboardData.getData('text/plain').slice(0, 500);
    if (!text || !enabled) return;
    event.preventDefault();
    send('text', { text });
  }
  return <section className="type-pad" aria-labelledby={`type-${peer.id}`}>
    <h2 id={`type-${peer.id}`}><Keyboard size={18} aria-hidden="true" /> {t('type.title', { device: peer.name })}</h2>
    <div className="type-pad-area" role="textbox" tabIndex={enabled ? 0 : -1} aria-disabled={!enabled || undefined} aria-label={t('type.title', { device: peer.name })} aria-describedby={`type-help-${peer.id}`} onKeyDown={keyDown} onPaste={paste}>
      {t('type.area')}
    </div>
    <p id={`type-help-${peer.id}`} className={ready ? 'small-muted' : 'warning-text'} role="status">{ready ? t('type.help', { device: peer.name }) : t('type.notReady', { device: peer.name })}</p>
    {error && <p className="error-text inline" role="alert">{error}</p>}
  </section>;
}
