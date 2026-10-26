import { useCallback, useEffect, useState } from 'react';

/**
 * Local display preferences. They apply at once and persist in the
 * background; storage can be missing, so every access is guarded.
 */
export type ThemeChoice = 'system' | 'light' | 'dark';
export type MotionChoice = 'system' | 'reduced' | 'full';
export type Density = 'comfortable' | 'compact';
export interface Preferences {
  theme: ThemeChoice;
  motion: MotionChoice;
  /** Percent, 90–150. */
  textSize: number;
  density: Density;
  /** Your own labels for other devices; never sent anywhere. */
  nicknames: Record<string, string>;
  /** When each device's Activity was last looked at, in ms. */
  lastViewed: Record<string, number>;
}
const KEY = 'oneconnect.ui.v3';
const LEGACY_THEME = 'oneconnect.ui.v2.theme';
export const TEXT_SIZES = [90, 100, 110, 125, 150] as const;
export const defaults: Preferences = { theme: 'system', motion: 'system', textSize: 100, density: 'comfortable', nicknames: {}, lastViewed: {} };

function read(): Preferences {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Partial<Preferences> | null;
    const legacy = localStorage.getItem(LEGACY_THEME);
    const theme = stored?.theme ?? (legacy === 'light' || legacy === 'dark' ? legacy : 'system');
    return {
      theme: ['system', 'light', 'dark'].includes(theme) ? theme : 'system',
      motion: stored?.motion && ['system', 'reduced', 'full'].includes(stored.motion) ? stored.motion : 'system',
      textSize: TEXT_SIZES.includes(stored?.textSize as typeof TEXT_SIZES[number]) ? stored!.textSize! : 100,
      density: stored?.density === 'compact' ? 'compact' : 'comfortable',
      nicknames: typeof stored?.nicknames === 'object' && stored.nicknames ? stored.nicknames : {},
      lastViewed: typeof stored?.lastViewed === 'object' && stored.lastViewed ? stored.lastViewed : {},
    };
  } catch { return defaults; }
}
function write(preferences: Preferences) {
  try { localStorage.setItem(KEY, JSON.stringify(preferences)); localStorage.removeItem(LEGACY_THEME); } catch { /* Preferences are optional. */ }
}
function systemTheme(): 'light' | 'dark' {
  return typeof window.matchMedia === 'function' && window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
}

export function usePreferences() {
  const [preferences, setPreferences] = useState(read);
  const update = useCallback((change: Partial<Preferences> | ((current: Preferences) => Partial<Preferences>)) => {
    setPreferences((current) => {
      const next = { ...current, ...(typeof change === 'function' ? change(current) : change) };
      write(next);
      return next;
    });
  }, []);
  const { theme, motion, textSize, density } = preferences;
  useEffect(() => {
    const root = document.documentElement;
    const apply = () => { root.dataset.theme = theme === 'system' ? systemTheme() : theme; };
    apply();
    if (theme !== 'system' || typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia('(prefers-color-scheme: light)');
    query.addEventListener?.('change', apply);
    return () => query.removeEventListener?.('change', apply);
  }, [theme]);
  useEffect(() => {
    const root = document.documentElement;
    if (motion === 'system') delete root.dataset.motion; else root.dataset.motion = motion;
    root.dataset.density = density;
    root.style.setProperty('--text-scale', String(textSize / 100));
  }, [motion, density, textSize]);
  return { preferences, update };
}
