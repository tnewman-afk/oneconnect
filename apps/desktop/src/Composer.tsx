import { useState } from 'react';
import { ClipboardPaste, ExternalLink, FileUp, Link2, LoaderCircle, Send } from 'lucide-react';
import { isLink, shareableText } from './model';
import type { Peer } from './model';
import { t } from './i18n';

interface Props {
  /** A device, or a group sending to all its devices. */
  peer: Pick<Peer, 'id' | 'name'>;
  canSend: boolean;
  /** Online status changes the hint; paired offline devices can queue content. */
  online: boolean;
  sending: boolean;
  error: string;
  filesBusy: boolean;
  onSend: (text: string, kind: 'text' | 'link') => Promise<boolean>;
  /** When the device opens links this PC sends (Open on device). */
  onOpen?: (url: string) => Promise<boolean>;
  onFiles: () => void;
  onPaste: () => Promise<string>;
}

/**
 * One composer per device. Enter sends, Shift+Enter adds a line, and a
 * message that is only a web address goes as a link. Paste reads the
 * clipboard only when pressed.
 */
export default function Composer({ peer, canSend, online, sending, error, filesBusy, onSend, onOpen, onFiles, onPaste }: Props) {
  const [text, setText] = useState('');
  const link = isLink(text);
  const id = `composer-${peer.id}`;
  async function submit() {
    if (sending || !canSend || !shareableText(text)) return;
    if (await onSend(text.trim(), link ? 'link' : 'text')) setText('');
  }
  return <form className="composer" onSubmit={(event) => { event.preventDefault(); void submit(); }}>
    <label className="visually-hidden" htmlFor={id}>{t('composer.label', { device: peer.name })}</label>
    <textarea id={id} rows={2} placeholder={online ? t('composer.placeholder') : t('composer.placeholderOffline', { device: peer.name })} value={text} maxLength={32768} disabled={!canSend} aria-describedby={error ? `${id}-error` : undefined} onChange={(event) => setText(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); void submit(); } }} />
    <div className="composer-bar">
      <button type="button" className="button small secondary" disabled={!canSend || filesBusy} onClick={onFiles}><FileUp size={16} />{t('composer.attach')}</button>
      <button type="button" className="button small secondary" disabled={!canSend} onClick={() => void onPaste().then((pasted) => { if (pasted) setText((current) => current ? `${current}${current.endsWith('\n') ? '' : '\n'}${pasted}` : pasted); })}><ClipboardPaste size={16} />{t('action.paste')}</button>
      <span className="composer-hint" aria-hidden="true">{t('composer.hint')}</span>
      {link && onOpen && online && <button type="button" className="button small secondary" disabled={!canSend || sending} onClick={() => void onOpen(text.trim()).then((sent) => { if (sent) setText(''); })}><ExternalLink size={16} />{t('action.openOn', { device: peer.name })}</button>}
      <button type="submit" className="button small primary" disabled={!canSend || !shareableText(text)} aria-busy={sending || undefined}>{sending ? <LoaderCircle size={16} className="spin" /> : link ? <Link2 size={16} /> : <Send size={16} />}{link ? t('action.sendLink') : t('action.send')}</button>
    </div>
    {error && <p className="error-text inline" id={`${id}-error`} role="alert">{error}</p>}
  </form>;
}
