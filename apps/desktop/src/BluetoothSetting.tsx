import { PermissionSwitch } from './components';
import * as native from './service';
import type { SettingsEditor } from './use-pc-settings';
import { t } from './i18n';

/**
 * Settings › Bluetooth: this PC listens for and dials paired devices over Bluetooth, and keeps
 * that link up beside Wi‑Fi so it takes over the moment Wi‑Fi drops (both on unless turned off).
 */
export default function BluetoothSetting({ settings, save, pending, error }: SettingsEditor) {
  const on = settings.bluetooth !== false;
  const dual = settings.dualLinks !== false;
  return <>
    <PermissionSwitch label={t('bluetooth.title')} description={t('bluetooth.pcHelp')} allowed={on} disabled={!!pending} pending={pending === 'bluetooth'} error={error?.section === 'bluetooth' ? error.message : ''} onChange={() => void save('bluetooth', () => native.setPcSettings({ ...settings, bluetooth: !on }))} />
    <PermissionSwitch label={t('bluetooth.dual')} description={t('bluetooth.dualHelp')} allowed={on && dual} disabled={!!pending || !on} pending={pending === 'dualLinks'} error={error?.section === 'dualLinks' ? error.message : ''} onChange={() => void save('dualLinks', () => native.setPcSettings({ ...settings, dualLinks: !dual }))} />
  </>;
}
