import { useEffect, useState } from 'react';
import type { Peer } from './model';
import * as native from './service';
import type { PcSettings, ShareSide } from './service';
import { t } from './i18n';

const SIDES: Array<ShareSide | 'off'> = ['off', 'left', 'right', 'top', 'bottom'];

/**
 * Shared mouse and keyboard (4.7): where this device sits beside the PC.
 * Moving the pointer off that edge controls it; moving back or Ctrl+Alt+Esc returns.
 * Only Windows can share its mouse; the device must let this PC use its input.
 */
export default function ShareInputSetting({ peer, editable }: { peer: Peer; editable: boolean }) {
  const [settings, setSettings] = useState<PcSettings>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    native.pcSettings().then((value) => { if (active) setSettings(value); }, () => {});
    return () => { active = false; };
  }, []);
  if (!settings) return null;
  const current = settings.share?.peerId === peer.id ? settings.share.side : 'off';
  const otherDevice = settings.share && settings.share.peerId !== peer.id;
  async function choose(side: ShareSide | 'off') {
    if (!settings) return;
    setBusy(true);
    try {
      setSettings(await native.setPcSettings({ ...settings, share: side === 'off' ? null : { peerId: peer.id, side } }));
      setError('');
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }
  return <div className="setting-row">
    <div><label htmlFor={`share-${peer.id}`}><strong>{t('shareInput.title')}</strong></label>
      <p>{t('shareInput.help', { device: peer.name })}{otherDevice ? ` ${t('shareInput.replaces')}` : ''}</p>
      {error && <p className="error-text inline" role="alert">{error}</p>}</div>
    <select id={`share-${peer.id}`} value={current} disabled={!editable || busy} onChange={(event) => void choose(event.target.value as ShareSide | 'off')}>
      {SIDES.map((side) => <option key={side} value={side}>{t(`shareInput.${side}`)}</option>)}
    </select>
  </div>;
}
