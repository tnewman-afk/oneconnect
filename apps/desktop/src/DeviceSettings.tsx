import { useState } from 'react';
import { ArrowLeft, Check, Copy, LoaderCircle, Minus, Plus, Unplug, Wifi } from 'lucide-react';
import { DeviceIcon, PermissionSwitch, deviceTypeLabel } from './components';
import { FEATURES, PERMISSION_FIELD, canSend, deviceStatus, peerAllows, peerSupports } from './model';
import type { Action, Feature, LocalBattery, Peer, Snapshot } from './model';
import * as native from './service';
import ShareInputSetting from './ShareInputSetting';
import { actionKey } from './use-service';
import type { ServiceState } from './use-service';
import { t } from './i18n';
import type { PlainKey } from './i18n';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;
const ADD_SHARED = 'shared-files';
interface Props {
  peer: Peer;
  data: Snapshot;
  localBattery?: LocalBattery | null;
  available: boolean;
  service: Service;
  nickname: string;
  onNickname: (nickname: string) => void;
  onBack: () => void;
  onForgotten: () => void;
  onCopy: (text: string) => void;
}

/** "Pixel 9 can…": what this PC lets the device do. */
const CAN: Record<Feature, { label: PlainKey; description?: PlainKey }> = {
  files: { label: 'grant.files', description: 'grant.filesDescription' },
  text: { label: 'grant.text' },
  battery: { label: 'grant.battery' },
  clipboard: { label: 'grant.clipboard' },
  media: { label: 'grant.media', description: 'grant.mediaDescription' },
  library: { label: 'grant.library', description: 'grant.libraryDescription' },
  ring: { label: 'grant.ring', description: 'grant.ringDescription' },
  lock: { label: 'grant.lock' },
  awake: { label: 'grant.awake', description: 'grant.awakeDescription' },
  open: { label: 'grant.open', description: 'grant.openDescription' },
  status: { label: 'grant.status', description: 'grant.statusDescription' },
  notifications: { label: 'grant.notifications', description: 'grant.notificationsDescription' },
  photos: { label: 'grant.photos', description: 'grant.photosDescription' },
  input: { label: 'grant.input', description: 'grant.inputDescription' },
  commands: { label: 'grant.commands', description: 'grant.commandsDescription' },
};
/** "You can…": what the device lets this PC do. */
const YOU_CAN: Record<Feature, PlainKey> = { files: 'youCan.files', text: 'youCan.text', battery: 'youCan.battery', clipboard: 'youCan.clipboard', media: 'youCan.media', library: 'youCan.library', ring: 'youCan.ring', lock: 'youCan.lock', awake: 'youCan.awake', open: 'youCan.open', status: 'youCan.status', notifications: 'youCan.notifications', photos: 'youCan.photos', input: 'youCan.input', commands: 'youCan.commands' };
const ORDER: Feature[] = ['files', 'text', 'battery', 'clipboard', 'media', 'library', 'ring', 'lock', 'awake', 'open', 'input', 'commands'];
/** What only a phone shares: never on this PC's list, but asked of the phone. */
const PHONE_ONLY: Feature[] = ['status', 'notifications', 'photos'];

export default function DeviceSettings({ peer, data, localBattery, available, service, nickname, onNickname, onBack, onForgotten, onCopy }: Props) {
  const [forget, setForget] = useState(false);
  const [draft, setDraft] = useState(nickname);
  const editable = available && peer.paired;
  const online = canSend(available, peer);
  const forgetKey = actionKey({ action: 'unpair', peerId: peer.id });
  const testKey = actionKey({ action: 'test_connection', peerId: peer.id });
  const requests = (data.grantRequests ?? []).filter((request) => request.peerId === peer.id && FEATURES.includes(request.feature as Feature));
  const describe = (feature: Feature) => {
    if (feature === 'clipboard') {
      const theirs = peerAllows(peer, 'clipboard');
      return theirs === undefined ? t('grant.clipboardDescription', { device: peer.name }) : theirs ? t('grant.clipboardOnThere', { device: peer.name }) : t('grant.clipboardOffThere', { device: peer.name });
    }
    if (feature === 'battery' && localBattery === null) return t('grant.batteryNone');
    if (feature === 'notifications') return t('grant.pcNotificationsDescription', { device: peer.name });
    const key = CAN[feature].description;
    return key ? t(key) : undefined;
  };
  return <article className="device-settings" aria-labelledby="device-settings-title">
    <header className="device-header">
      <button className="icon-button back-button" onClick={onBack} aria-label={t('action.backToDevice', { device: peer.name })}><ArrowLeft size={20} /></button>
      <span className="device-icon large"><DeviceIcon type={peer.deviceType} platform={peer.platform} size={26} /></span>
      <div className="device-heading"><h1 id="device-settings-title">{t('device.settingsNamed', { device: peer.name })}</h1><p className="device-status-line"><span>{deviceTypeLabel(peer.deviceType, peer.platform)}</span><i>·</i><span>{deviceStatus(available, peer)}</span></p></div>
    </header>

    {requests.map((request) => {
      const feature = request.feature as Feature;
      const allow: Action = { action: 'set_permission', peerId: peer.id, permission: feature, value: 'allow' };
      return <div className="request-banner" role="status" key={request.id}><div><strong>{t('ask.incoming', { device: peer.name, feature: t(CAN[feature].label).toLowerCase() })}</strong></div>
        <button className="button small secondary" onClick={() => void service.run({ action: 'dismiss_grant_request', requestId: request.id })}>{t('action.notNow')}</button>
        <button className="button small primary" aria-busy={service.pending(actionKey(allow)) || undefined} onClick={() => void service.run(allow).then((response) => { if (response) void service.run({ action: 'dismiss_grant_request', requestId: request.id }); })}>{t('action.allow')}</button></div>;
    })}

    <section className="settings-section" aria-labelledby="about-device"><h2 id="about-device">{t('deviceSettings.about')}</h2>
      <div className="setting-row"><div><strong>{t('deviceSettings.theirName')}</strong><p>{t('deviceSettings.theirNameHelp', { device: peer.name })}</p></div><span className="setting-value">{peer.name}</span></div>
      <form className="setting-row" onSubmit={(event) => { event.preventDefault(); onNickname(draft.trim()); }}><div><label htmlFor="nickname"><strong>{t('deviceSettings.nickname')}</strong></label><p>{t('deviceSettings.nicknameHelp')}</p></div><div className="input-with-button compact"><input id="nickname" value={draft} maxLength={64} placeholder={peer.name} onChange={(event) => setDraft(event.target.value)} /><button type="submit" disabled={draft.trim() === nickname}><Check size={16} />{t('action.save')}</button></div></form>
    </section>

    <section className="settings-section" aria-labelledby="device-can"><h2 id="device-can">{t('deviceSettings.deviceCan', { device: peer.name })}</h2>
      {/* On Linux this PC shares other apps' notifications too (Windows offers no listener). */}
      {(data.localDevice.platform === 'linux' ? [...ORDER, 'notifications' as const] : ORDER).map((feature) => {
        if (feature === 'files') return <FilesGrant key={feature} peer={peer} editable={editable} service={service} />;
        const field = PERMISSION_FIELD[feature];
        const allowed = peer.permissions?.[field] === true;
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: feature, value: allowed ? 'block' : 'allow' };
        const key = actionKey(action);
        const toggle = <PermissionSwitch key={feature} label={t(CAN[feature].label)} description={describe(feature)} allowed={allowed} disabled={!editable} pending={service.pending(key)} error={service.errorFor(key)} onChange={() => void service.run(action)} />;
        if (feature !== 'library' || !allowed) return toggle;
        // Choosing what to share sits next to the switch, not on another screen.
        return <div key={feature}>{toggle}<div className="setting-row"><div><strong>{t('library.yours')}</strong><p>{t('deviceSettings.sharedCount', { count: data.sharedItems?.length ?? 0 })}</p></div><button className="button small secondary" disabled={!available} aria-busy={service.pending(ADD_SHARED) || undefined} onClick={() => { if (!service.pending(ADD_SHARED)) void service.run(() => native.publishLibraryFiles(false), ADD_SHARED); }}><Plus size={15} />{t('library.add')}</button></div></div>;
      })}
      <p className="sharing-note">{t('grant.offNote')}</p>
    </section>

    <section className="settings-section" aria-labelledby="you-can"><h2 id="you-can">{t('deviceSettings.youCan')}</h2>
      <p className="muted-text">{t('deviceSettings.youCanHelp', { device: peer.name })}</p>
      {peer.grantsFromPeer == null ? <p className="small-muted">{t('deviceSettings.youCanUnknown', { device: peer.name })}</p> : <ul className="you-can-list">{[...ORDER, ...PHONE_ONLY].filter((feature) => peerSupports(peer, feature)).map((feature) => {
        const allowed = peerAllows(peer, feature) === true;
        const key = actionKey({ action: 'request_grant', peerId: peer.id, feature });
        // On a phone, input means typing through its OneConnect keyboard.
        const label = feature === 'input' && peer.platform === 'android' ? 'youCan.typeOn' : YOU_CAN[feature];
        return <li key={feature}><span className={`grant-mark ${allowed ? 'on' : ''}`} aria-hidden="true">{allowed ? <Check size={14} /> : <Minus size={14} />}</span><span className="grant-label">{t(label)}<span className="visually-hidden">{allowed ? t('grant.allowedSuffix') : t('grant.notAllowedSuffix')}</span></span>
          {!allowed && <button className="text-button" disabled={!online} aria-label={t('ask.namedFeature', { device: peer.name, feature: t(label).toLowerCase() })} aria-busy={service.pending(key) || undefined} onClick={() => void service.run({ action: 'request_grant', peerId: peer.id, feature })}>{service.pending(key) ? <LoaderCircle size={14} className="spin" /> : null}{t('action.askDevice', { device: peer.name })}</button>}
          {service.errorFor(key) && <span className="error-text inline" role="alert">{service.errorFor(key)}</span>}</li>;
      })}</ul>}
    </section>

    <section className="settings-section" aria-labelledby="when-away"><h2 id="when-away">{t('deviceSettings.automations')}</h2>
      <p className="muted-text">{t('deviceSettings.whenAway', { device: peer.name })}</p>
      {data.localDevice.platform === 'windows' && peerAllows(peer, 'input') === true && <ShareInputSetting peer={peer} editable={editable} />}
      {(() => {
        const on = peer.permissions?.lockWhenAway === true;
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: 'proximity', value: on ? 'block' : 'allow' };
        return <PermissionSwitch label={t('deviceSettings.lockWhenAway')} description={t('deviceSettings.lockWhenAwayHelp', { device: peer.name })} allowed={on} disabled={!editable} pending={service.pending(actionKey(action))} error={service.errorFor(actionKey(action))} onChange={() => void service.run(action)} />;
      })()}
      {peer.capabilities?.['calls.share'] ? (() => {
        // Needs "Control your media and volume" for this device, which pausing uses.
        const on = peer.permissions?.pauseForCalls === true;
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: 'calls', value: on ? 'block' : 'allow' };
        return <PermissionSwitch label={t('deviceSettings.pauseForCalls')} description={t('deviceSettings.pauseForCallsHelp')} allowed={on} disabled={!editable || peer.permissions?.shareMedia !== true} pending={service.pending(actionKey(action))} error={service.errorFor(actionKey(action))} onChange={() => void service.run(action)} />;
      })() : null}
      {peerSupports(peer, 'status') && peerAllows(peer, 'status') === true && (() => {
        // Its Do Not Disturb arrives with its phone status.
        const on = peer.permissions?.followFocus === true;
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: 'followFocus', value: on ? 'block' : 'allow' };
        return <PermissionSwitch label={t('deviceSettings.followFocus')} description={t('deviceSettings.followFocusHelp', { device: peer.name })} allowed={on} disabled={!editable} pending={service.pending(actionKey(action))} error={service.errorFor(actionKey(action))} onChange={() => void service.run(action)} />;
      })()}
      {peerSupports(peer, 'notifications') && peerAllows(peer, 'notifications') === true && (() => {
        // Routing (4.3): with several PCs, its notifications pop up where the person is.
        const on = peer.permissions?.notesWhenActive === true;
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: 'notesWhenActive', value: on ? 'block' : 'allow' };
        return <PermissionSwitch label={t('deviceSettings.notesWhenActive')} description={t('deviceSettings.notesWhenActiveHelp', { device: peer.name })} allowed={on} disabled={!editable} pending={service.pending(actionKey(action))} error={service.errorFor(actionKey(action))} onChange={() => void service.run(action)} />;
      })()}
      {peerAllows(peer, 'battery') === true && (() => {
        // Needs its battery, which it shares with this PC.
        const on = peer.permissions?.alertLowBattery === true;
        const action: Action = { action: 'set_permission', peerId: peer.id, permission: 'batteryAlert', value: on ? 'block' : 'allow' };
        return <PermissionSwitch label={t('deviceSettings.batteryAlert')} description={t('deviceSettings.batteryAlertHelp', { device: peer.name })} allowed={on} disabled={!editable} pending={service.pending(actionKey(action))} error={service.errorFor(actionKey(action))} onChange={() => void service.run(action)} />;
      })()}
    </section>

    <section className="settings-section" aria-labelledby="connection"><h2 id="connection">{t('deviceSettings.connection')}</h2>
      <div className="setting-row"><div><strong>{t('deviceSettings.status')}</strong><p>{deviceStatus(available, peer)}</p></div><button className="button small secondary" disabled={!online} aria-busy={service.pending(testKey) || undefined} onClick={() => void service.run({ action: 'test_connection', peerId: peer.id })}>{service.pending(testKey) ? <LoaderCircle size={15} className="spin" /> : <Wifi size={15} />}{t('action.testConnection')}</button></div>
      {service.errorFor(testKey) && <p className="error-text inline" role="alert">{service.errorFor(testKey)}</p>}
      <div className="setting-row"><div><strong>{t('deviceSettings.addresses')}</strong><ul className="address-list">{(peer.addresses?.length ? peer.addresses : [peer.address]).filter(Boolean).map((address) => <li key={address}><code>{address}</code><button className="icon-button" aria-label={t('action.copyNamed', { text: address })} onClick={() => onCopy(address)}><Copy size={15} /></button></li>)}</ul></div></div>
    </section>

    <section className="settings-section danger-zone" aria-labelledby="forget"><h2 id="forget" className="visually-hidden">{t('action.forgetDevice')}</h2>
      {forget ? <div className="revoke-confirm" role="alertdialog" aria-labelledby="forget-question"><p id="forget-question">{t('forget.question', { device: peer.name })}</p><div><button className="button secondary" onClick={() => setForget(false)}>{t('action.cancel')}</button><button className="button danger" disabled={!available} aria-busy={service.pending(forgetKey) || undefined} onClick={() => { if (!service.pending(forgetKey)) void service.run({ action: 'unpair', peerId: peer.id }).then((response) => { if (response) onForgotten(); }); }}>{t('action.forget')}</button></div>{service.errorFor(forgetKey) && <p className="error-text" role="alert">{service.errorFor(forgetKey)}</p>}</div>
        : <button className="button secondary danger-outline" disabled={!available} onClick={() => setForget(true)}><Unplug size={15} />{t('action.forgetDevice')}</button>}
    </section>
  </article>;
}

/** Send you files: Accept automatically, Ask each time or Don't allow. */
function FilesGrant({ peer, editable, service }: { peer: Peer; editable: boolean; service: Service }) {
  const current = !peer.permissions?.receiveFiles ? 'block' : peer.permissions.askFiles ? 'ask' : 'allow';
  const key = actionKey({ action: 'set_permission', peerId: peer.id, permission: 'files', value: 'allow' });
  const options: Array<['allow' | 'ask' | 'block', string]> = [['allow', t('grant.filesAuto')], ['ask', t('grant.filesAsk')], ['block', t('grant.filesBlock')]];
  return <fieldset className="sharing-control files-grant" disabled={!editable} aria-busy={service.pending(key) || undefined}>
    <legend><strong>{t('grant.files')}</strong></legend>
    <p>{t('grant.filesDescription')}</p>
    <div className="segmented">{options.map(([value, label]) => <label key={value} className={current === value ? 'selected' : ''}><input type="radio" name={`files-${peer.id}`} value={value} checked={current === value} onChange={() => { if (!service.pending(key)) void service.run({ action: 'set_permission', peerId: peer.id, permission: 'files', value }, key); }} />{label}</label>)}</div>
    {service.errorFor(key) && <p className="error-text inline" role="alert">{service.errorFor(key)}</p>}
  </fieldset>;
}
