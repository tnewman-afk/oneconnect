import { useState } from 'react';
import { Check, ChevronRight, FolderOpen, LoaderCircle } from 'lucide-react';
import ConnectionAddresses from './ConnectionAddresses';
import Library from './Library';
import PcActions from './PcActions';
import BluetoothSetting from './BluetoothSetting';
import { usePcSettings } from './use-pc-settings';
import { DeviceIcon } from './components';
import { FEATURES, PERMISSION_FIELD, nameProblem } from './model';
import type { Feature, Peer, Snapshot } from './model';
import { TEXT_SIZES } from './preferences';
import type { Density, MotionChoice, Preferences, ThemeChoice } from './preferences';
import type { ServiceState } from './use-service';
import { t } from './i18n';
import type { PlainKey } from './i18n';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor' | 'clearError'>;
export interface HostSettings { autostart?: boolean; notifications?: boolean; globalShortcut?: boolean; tray?: boolean }
interface Props {
  data?: Snapshot;
  available: boolean;
  service: Service;
  preferences: Preferences;
  onPreferences: (change: Partial<Preferences>) => void;
  host: HostSettings;
  onHost: (change: HostSettings) => void;
  hostError: string;
  onCopy: (text: string) => Promise<void>;
  onOpenReceived: () => void;
  onOpenDevice: (peer: Peer) => void;
  onHelp: () => void;
  onShortcuts: () => void;
  onQuit: () => void;
}
const RENAME = 'rename_local';
const HISTORY = 'history-retention';
const CLEAR = 'clear-history';
const ACCESS: Record<Feature, PlainKey> = { files: 'access.files', text: 'access.text', battery: 'access.battery', clipboard: 'access.clipboard', media: 'access.media', library: 'access.library', ring: 'access.ring', lock: 'access.lock', awake: 'access.awake', open: 'access.open', status: 'access.status', notifications: 'access.notifications', input: 'access.input', commands: 'access.commands', photos: 'access.photos' };

function Choice<T extends string | number>({ legend, name, value, options, onChange }: { legend: string; name: string; value: T; options: Array<[T, string]>; onChange: (value: T) => void }) {
  return <fieldset className="choice-field"><legend className="field-label">{legend}</legend><div className="segmented">{options.map(([option, label]) => <label key={String(option)} className={value === option ? 'selected' : ''}><input type="radio" name={name} value={String(option)} checked={value === option} onChange={() => onChange(option)} />{label}</label>)}</div></fieldset>;
}
function HostSwitch({ label, description, checked, disabled, onChange }: { label: string; description: string; checked: boolean | undefined; disabled: boolean; onChange: (value: boolean) => void }) {
  return <div className="setting-row"><div><strong>{label}</strong><p>{description}</p></div><button className="sharing-switch" type="button" role="switch" aria-label={label} aria-checked={checked === true} disabled={disabled || checked === undefined} onClick={() => onChange(!checked)}><span className="switch-thumb"><Check size={12} /></span></button></div>;
}

/** The same sections, in the same order, as the Android app (plan §6.9). */
export default function Settings({ data, available, service, preferences, onPreferences, host, onHost, hostError, onCopy, onOpenReceived, onOpenDevice, onHelp, onShortcuts, onQuit }: Props) {
  const [draft, setDraft] = useState<string>();
  const pc = usePcSettings(available);
  const localName = data?.localDevice.name ?? '';
  const value = draft ?? localName;
  const problem = draft !== undefined ? nameProblem(draft) : '';
  const unchanged = draft === undefined || draft.trim() === localName;
  const peers = data?.peers.filter((peer) => peer.paired) ?? [];
  function save() {
    if (unchanged || problem) { setDraft(undefined); return; }
    void service.run({ action: 'rename_local', name: value.trim() }).then((response) => { if (response) setDraft(undefined); });
  }
  return <div className="settings-page">
    <header className="page-heading"><h1>{t('nav.settings')}</h1></header>

    <section className="settings-section" aria-labelledby="settings-this-pc"><h2 id="settings-this-pc">{t('local.thisPc')}</h2>
      <form onSubmit={(event) => { event.preventDefault(); save(); }}><label className="field-label" htmlFor="device-name">{t('local.nameField')}</label>
        <div className="input-with-button rename-input"><input id="device-name" value={value} maxLength={80} disabled={!available} aria-invalid={Boolean(problem) || undefined} aria-describedby="device-name-help" onChange={(event) => { setDraft(event.target.value); service.clearError(RENAME); }} onKeyDown={(event) => { if (event.key === 'Escape') setDraft(undefined); }} />
          <button type="submit" disabled={!available || service.pending(RENAME) || unchanged || Boolean(problem)}>{service.pending(RENAME) ? <LoaderCircle size={17} className="spin" /> : <Check size={17} />}<span>{t('action.save')}</span></button></div>
        <p className={problem || service.errorFor(RENAME) ? 'error-text inline' : 'field-help'} id="device-name-help">{problem || service.errorFor(RENAME) || (localName ? t('local.preview', { name: value.trim() || localName }) : t('local.renameHelp'))}</p></form>
    </section>

    <section className="settings-section" aria-labelledby="settings-connections"><h2 id="settings-connections">{t('settings.connections')}</h2>
      <HostSwitch label={t('settings.autostart')} description={t('settings.autostartHelp')} checked={host.autostart} disabled={!available} onChange={(autostart) => onHost({ autostart })} />
      <ConnectionAddresses available={available} port={data?.localDevice.port} onCopy={onCopy} />
      {data?.localDevice.port ? <div className="setting-row"><div><strong>{t('settings.port')}</strong><p>{t('settings.portHelp')}</p></div><code className="setting-value">{data.localDevice.port}</code></div> : null}
    </section>

    <section className="settings-section" aria-labelledby="settings-received"><h2 id="settings-received">{t('settings.receivedFiles')}</h2>
      <div className="setting-row"><div><strong>{t('settings.saveTo')}</strong><p><code>{data?.receiveDirectory ?? t('settings.desktopOnly')}</code></p></div><button className="button small secondary" disabled={!available || !data?.receiveDirectory} onClick={onOpenReceived}><FolderOpen size={15} />{t('action.openFolder')}</button></div>
    </section>

    {available && pc.failed && <div className="setting-row" role="alert"><p className="error-text">{t('settings.pcLoadError')}</p><button className="button small secondary" onClick={pc.retry}>{t('action.retry')}</button></div>}
    {available && pc.editor && <section className="settings-section" aria-labelledby="settings-bluetooth"><h2 id="settings-bluetooth">{t('bluetooth.section')}</h2><BluetoothSetting {...pc.editor} /></section>}

    <section className="settings-section" aria-labelledby="settings-guests"><h2 id="settings-guests">{t('guest.title')}</h2>
      <div className="setting-row"><div><p>{t('guest.help')}</p></div>
        {data?.guestUntil ? <button className="button small secondary" disabled={!available || service.pending('close_guest_window')} onClick={() => void service.run({ action: 'close_guest_window' })}>{t('guest.stop')}</button>
          : <button className="button small secondary" disabled={!available || service.pending('open_guest_window')} onClick={() => void service.run({ action: 'open_guest_window' })}>{t('guest.open')}</button>}</div>
      {service.errorFor('open_guest_window') && <p className="error-text inline" role="alert">{service.errorFor('open_guest_window')}</p>}
    </section>

    <section className="settings-section" aria-labelledby="settings-history"><h2 id="settings-history">{t('settings.history')}</h2>
      <p className="muted-text">{t('settings.historyHelp')}</p>
      <Choice<number> legend={t('settings.historyKeep')} name="history" value={data?.historyRetentionDays ?? 7} options={[[0, t('choice.untilRestart')], [7, t('choice.days', { count: 7 })], [30, t('choice.days', { count: 30 })]]} onChange={(days) => void service.run({ action: 'set_history_retention', days: days as 0 | 7 | 30 }, HISTORY)} />
      <div className="setting-row"><div><strong>{t('settings.clearHistory')}</strong><p>{t('settings.clearHistoryHelp')}</p></div><button className="button small secondary" disabled={!available} aria-busy={service.pending(CLEAR) || undefined} onClick={() => void service.run({ action: 'clear_history' }, CLEAR)}>{t('settings.clearHistory')}</button></div>
      {(service.errorFor(HISTORY) || service.errorFor(CLEAR)) && <p className="error-text inline" role="alert">{service.errorFor(HISTORY) || service.errorFor(CLEAR)}</p>}
    </section>

    <section className="settings-section" aria-labelledby="settings-notifications"><h2 id="settings-notifications">{t('settings.notifications')}</h2>
      <HostSwitch label={t('settings.notify')} description={t('settings.notifyHelp')} checked={host.notifications} disabled={false} onChange={(notifications) => onHost({ notifications })} />
      {hostError && <p className="error-text inline" role="alert">{hostError}</p>}
    </section>

    <section className="settings-section" aria-labelledby="settings-shared"><h2 id="settings-shared">{t('settings.sharedFiles')}</h2>
      {data ? <Library photos={false} data={data} available={available} service={service} /> : <p className="small-muted">{t('settings.desktopOnly')}</p>}
    </section>

    {available && pc.editor && <PcActions {...pc.editor} />}

    <section className="settings-section" aria-labelledby="settings-appearance"><h2 id="settings-appearance">{t('settings.appearance')}</h2>
      <Choice<ThemeChoice> legend={t('settings.theme')} name="theme" value={preferences.theme} options={[['system', t('choice.matchSystem')], ['light', t('choice.light')], ['dark', t('choice.dark')]]} onChange={(theme) => onPreferences({ theme })} />
      <Choice<MotionChoice> legend={t('settings.motion')} name="motion" value={preferences.motion} options={[['system', t('choice.matchSystem')], ['reduced', t('choice.reduced')], ['full', t('choice.full')]]} onChange={(motion) => onPreferences({ motion })} />
      <Choice<number> legend={t('settings.textSize')} name="text-size" value={preferences.textSize} options={TEXT_SIZES.map((size) => [size, t('settings.percent', { value: size })])} onChange={(textSize) => onPreferences({ textSize })} />
      <Choice<Density> legend={t('settings.density')} name="density" value={preferences.density} options={[['comfortable', t('choice.comfortable')], ['compact', t('choice.compact')]]} onChange={(density) => onPreferences({ density })} />
    </section>

    <section className="settings-section" aria-labelledby="settings-privacy"><h2 id="settings-privacy">{t('settings.privacy')}</h2>
      <p className="muted-text">{t('settings.privacyHelp')}</p>
      {peers.length ? <ul className="access-overview">{peers.map((peer) => {
        const allowed = FEATURES.filter((feature) => peer.permissions?.[PERMISSION_FIELD[feature]]);
        return <li key={peer.id}><button className="access-row" onClick={() => onOpenDevice(peer)}><span className="device-icon"><DeviceIcon type={peer.deviceType} platform={peer.platform} size={18} /></span><span><strong>{peer.name}</strong><small>{allowed.length ? t('access.summary', { device: peer.name, list: allowed.map((feature) => t(ACCESS[feature])).join(', ') }) : t('access.nothing', { device: peer.name })}</small></span><ChevronRight size={16} aria-hidden="true" /></button></li>;
      })}</ul> : <p className="small-muted">{t('settings.privacyEmpty')}</p>}
    </section>

    <section className="settings-section" aria-labelledby="settings-shortcuts"><h2 id="settings-shortcuts">{t('settings.shortcuts')}</h2>
      <HostSwitch label={t('settings.globalShortcut')} description={t('settings.globalShortcutHelp')} checked={host.globalShortcut} disabled={false} onChange={(globalShortcut) => onHost({ globalShortcut })} />
    </section>

    <section className="settings-section" aria-labelledby="settings-help"><h2 id="settings-help">{t('nav.help')}</h2>
      <div className="setting-row"><div><strong>{t('help.connectionHelp')}</strong><p>{t('help.connectionHelpShort')}</p></div><button className="button small secondary" onClick={onHelp}>{t('action.open')}</button></div>
      <div className="setting-row"><div><strong>{t('help.shortcuts')}</strong><p>{t('help.shortcutsShort')}</p></div><button className="button small secondary" onClick={onShortcuts}>{t('action.show')}</button></div>
    </section>

    <section className="settings-section" aria-labelledby="settings-about"><h2 id="settings-about">{t('settings.about')}</h2>
      <div className="setting-row"><div><strong>{t('app.name')}</strong><p>{t('settings.version')}</p></div></div>
      {host.tray === false && <div className="setting-row"><div><strong>{t('settings.quit')}</strong><p>{t('settings.quitHelp')}</p></div><button className="button small secondary" onClick={onQuit}>{t('action.quit')}</button></div>}
    </section>
  </div>;
}
