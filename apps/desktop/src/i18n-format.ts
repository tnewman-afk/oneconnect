/** Parsed ICU parts, produced by scripts/lib/icu.mjs at generation time. */
export type MessagePart =
  | string
  | { type: 'arg'; name: string }
  | { type: 'count'; name: string }
  | { type: 'plural'; name: string; branches: Partial<Record<'=0' | '=1' | 'one' | 'other', readonly MessagePart[]>> };

const plurals = new Intl.PluralRules('en');
const numbers = new Intl.NumberFormat('en');

export function format(parts: readonly MessagePart[], params: Record<string, string | number> = {}): string {
  let out = '';
  for (const part of parts) {
    if (typeof part === 'string') { out += part; continue; }
    const value = params[part.name];
    if (part.type === 'arg') out += String(value ?? '');
    else if (part.type === 'count') out += numbers.format(Number(value));
    else {
      const count = Number(value);
      const exact = part.branches[`=${count}` as '=0' | '=1'];
      const branch = exact ?? part.branches[plurals.select(count) as 'one' | 'other'] ?? part.branches.other ?? [];
      out += format(branch, params);
    }
  }
  return out;
}
