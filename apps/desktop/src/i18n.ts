import { messages } from './generated/strings';
import type { StringKey, StringParams } from './generated/strings';
import { format } from './i18n-format';

export type { StringKey } from './generated/strings';
/** Keys that take no values, for lookup tables. */
export type PlainKey = { [K in StringKey]: StringParams[K] extends undefined ? K : never }[StringKey];

/** Every user-facing string comes from packages/strings/en.json. */
export function t<K extends StringKey>(key: K, ...params: StringParams[K] extends undefined ? [] : [StringParams[K]]): string {
  return format(messages[key], params[0] as Record<string, string | number> | undefined);
}
