import { useState } from 'react';
import { LoaderCircle } from 'lucide-react';
import { FEATURES, PERMISSION_FIELD, trustDefaults } from './model';
import type { Action, Feature, Peer, ServiceResponse } from './model';
import { t } from './i18n';
import type { PlainKey } from './i18n';

const LABELS: Record<Feature, PlainKey> = { files: 'grant.files', text: 'grant.text', battery: 'grant.battery', clipboard: 'grant.clipboardSetup', media: 'grant.media', library: 'grant.library', ring: 'grant.ring', lock: 'grant.lock', awake: 'grant.awake', open: 'grant.open', status: 'grant.status', notifications: 'grant.notifications', input: 'grant.input', commands: 'grant.commands', photos: 'grant.photos' };
const ORDER: Feature[] = ['files', 'text', 'battery', 'clipboard', 'media', 'ring', 'lock', 'awake', 'open', 'library'];

/**
 * "Choose what to share with Pixel 9": one explicit moment at pairing instead
 * of hunting for switches later. Everything can be changed in device settings.
 */
export default function ShareSetup({ peer, run, onDone }: { peer: Peer; run: (action: Action, key?: string) => Promise<ServiceResponse | undefined>; onDone: () => void }) {
  const [mine, setMine] = useState(true);
  const [choices, setChoices] = useState<Record<Feature, boolean>>(() => trustDefaults(true));
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState('');
  function choose(owner: boolean) { setMine(owner); setChoices(trustDefaults(owner)); }
  async function done() {
    setSaving(true); setProblem('');
    for (const feature of FEATURES) {
      const wanted = choices[feature];
      // Someone else's device asks before each file (plan §12.1).
      const value = !wanted ? 'block' : feature === 'files' && !mine ? 'ask' : 'allow';
      const current = peer.permissions?.[PERMISSION_FIELD[feature]] !== true ? 'block' : feature === 'files' && peer.permissions?.askFiles ? 'ask' : 'allow';
      if (current === value) continue;
      const response = await run({ action: 'set_permission', peerId: peer.id, permission: feature, value }, 'share-setup');
      if (!response?.ok) { setSaving(false); setProblem(t('setup.failed')); return; }
    }
    // "It's mine" also puts it in My devices, to send to all of them at once.
    if (mine && !(await run({ action: 'add_to_my_devices', peerId: peer.id }, 'share-setup'))?.ok) { setSaving(false); setProblem(t('setup.failed')); return; }
    setSaving(false);
    onDone();
  }
  return <form className="share-setup" onSubmit={(event) => { event.preventDefault(); void done(); }}>
    <fieldset className="choice-field"><legend>{t('setup.whose', { device: peer.name })}</legend><div className="segmented">
      <label className={mine ? 'selected' : ''}><input type="radio" name="owner" checked={mine} onChange={() => choose(true)} />{t('setup.mine')}</label>
      <label className={!mine ? 'selected' : ''}><input type="radio" name="owner" checked={!mine} onChange={() => choose(false)} />{t('setup.someoneElse')}</label>
    </div></fieldset>
    <fieldset className="setup-grants"><legend>{t('deviceSettings.deviceCan', { device: peer.name })}<span className="small-muted">{mine ? t('setup.recommendedMine') : t('setup.recommendedOther')}</span></legend>
      {ORDER.map((feature) => <label key={feature} className="check-row"><input type="checkbox" checked={choices[feature]} onChange={(event) => setChoices((current) => ({ ...current, [feature]: event.target.checked }))} /><span>{t(LABELS[feature])}</span></label>)}
      <p className="small-muted">{t('setup.sensitiveLater')}</p>
    </fieldset>
    {problem && <p className="error-text" role="alert">{problem}</p>}
    <div className="modal-actions"><button type="submit" className="button primary" disabled={saving} aria-busy={saving || undefined}>{saving && <LoaderCircle size={16} className="spin" />}{t('action.done')}</button></div>
  </form>;
}
