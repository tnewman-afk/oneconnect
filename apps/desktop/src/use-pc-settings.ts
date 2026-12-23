import { useEffect, useRef, useState } from 'react';
import * as native from './service';
import type { PcSettings } from './service';

type Section = 'bluetooth' | 'dualLinks' | 'commands' | 'folders';
export type SettingsEditor = {
  settings: PcSettings;
  pending?: Section;
  error?: { section: Section; message: string };
  save: (section: Section, change: () => Promise<PcSettings>) => Promise<boolean>;
};

/** The daemon replaces the entire document on save. Use one copy and one
 * writer for Bluetooth, quick actions and folders on the Settings page. */
export function usePcSettings(available: boolean) {
  const [settings, setSettings] = useState<PcSettings>();
  const [failed, setFailed] = useState(false);
  const [revision, reload] = useState(0);
  const [pending, setPending] = useState<Section>();
  const [error, setError] = useState<SettingsEditor['error']>();
  const writing = useRef(false);
  useEffect(() => {
    let active = true;
    setSettings(undefined);
    setFailed(false);
    setError(undefined);
    if (available) native.pcSettings().then(
      value => { if (active) setSettings(value); },
      () => { if (active) setFailed(true); },
    );
    return () => { active = false; };
  }, [available, revision]);
  const save: SettingsEditor['save'] = async (section, change) => {
    if (writing.current || !available) return false;
    writing.current = true;
    setPending(section);
    setError(undefined);
    try {
      setSettings(await change());
      return true;
    } catch (reason) {
      setError({ section, message: String(reason) });
      return false;
    } finally {
      writing.current = false;
      setPending(undefined);
    }
  };
  const editor = settings && { settings, pending, error, save };
  return { editor, failed, retry: () => reload(value => value + 1) };
}
