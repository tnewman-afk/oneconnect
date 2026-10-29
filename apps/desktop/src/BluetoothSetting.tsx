import { useEffect, useState } from 'react';
import { PermissionSwitch } from './components';
import * as native from './service';
import type { PcSettings } from './service';
import { t } from './i18n';

/**
 * Settings › Bluetooth: this PC listens for and dials paired devices over Bluetooth, and keeps
 * that link up beside Wi‑Fi so it takes over the moment Wi‑Fi drops (both on unless turned off).
 */
export default function BluetoothSetting() {
  const [settings, setSettings] = useState<PcSettings>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => {
    let active = true;
    native.pcSettings().then((value) => { if (active) setSettings(value); }, () => {});
    return () => { active = false; };
  }, []);
  if (!settings) return null;
  const on = settings.bluetooth !== false;
  const dual = settings.dualLinks !== false;
  async function save(change: Partial<PcSettings>) {
    if (!settings) return;
    setBusy(true);
    try { setSettings(await native.setPcSettings({ ...settings, ...change })); setError(''); }
    catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  }
  return <>
    <PermissionSwitch label={t('bluetooth.title')} description={t('bluetooth.pcHelp')} allowed={on} disabled={busy} pending={busy} error={error} onChange={() => void save({ bluetooth: !on })} />
    <PermissionSwitch label={t('bluetooth.dual')} description={t('bluetooth.dualHelp')} allowed={on && dual} disabled={busy || !on} onChange={() => void save({ dualLinks: !dual })} />
  </>;
}
