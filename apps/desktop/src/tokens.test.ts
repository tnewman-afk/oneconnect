/// <reference types="node" />
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Vitest runs from the desktop package; CSS imports are stubbed in tests.
const css = readFileSync(resolve(process.cwd(), 'src/styles.css'), 'utf8');
const generated = readFileSync(resolve(process.cwd(), 'src/generated/tokens.css'), 'utf8');

// WCAG 2.x contrast over the theme tokens actually shipped, generated from packages/design-tokens.
function tokens(selector: string): Record<string, string> {
  const css = generated;
  const start = css.indexOf(`${selector} {`);
  expect(start, `${selector} block`).toBeGreaterThanOrEqual(0);
  const block = css.slice(start, css.indexOf('}', start));
  return Object.fromEntries([...block.matchAll(/--([a-z-]+):\s*(#[0-9a-f]{3,8})/gi)].map(([, name, value]) => [name, value]));
}
function luminance(hex: string): number {
  const value = hex.length === 4 ? hex.slice(1).split('').map((c) => c + c).join('') : hex.slice(1, 7);
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(value.slice(i, i + 2), 16) / 255).map((c) => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}
const themes = { dark: tokens(':root'), light: { ...tokens(':root'), ...tokens(":root[data-theme='light']") } };

describe.each(Object.entries(themes))('%s theme tokens', (_, theme) => {
  const surfaces = ['bg', 'surface', 'sidebar', 'surface-soft', 'surface-high'];
  it.each(['text', 'muted', 'subtle', 'accent', 'online', 'danger', 'warning'])('%s text meets 4.5:1 on every surface (1.4.3)', (role) => {
    for (const surface of surfaces) expect(contrast(theme[role], theme[surface]), `${role} on ${surface}`).toBeGreaterThanOrEqual(4.5);
  });
  it('control borders meet 3:1 against the surfaces around them (1.4.11)', () => {
    for (const surface of surfaces) expect(contrast(theme['control-border'], theme[surface]), `control border on ${surface}`).toBeGreaterThanOrEqual(3);
  });
});

it('keeps the interface neutral: only a status has a colour', () => {
  const status = new Set(['online', 'danger', 'warning', 'warning-dim']);
  for (const [name, theme] of Object.entries(themes)) for (const [role, value] of Object.entries(theme)) {
    if (status.has(role)) continue;
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(value.slice(i, i + 2), 16));
    expect(Math.max(r, g, b) - Math.min(r, g, b), `${role} in ${name}`).toBeLessThanOrEqual(10);
  }
});

it('sets no text smaller than 12 px', () => {
  const sizes = [...`${css}${generated}`.matchAll(/(?:font-size|-size):\s*([\d.]+)px/g)].map(([, size]) => Number(size));
  expect(sizes.length).toBeGreaterThan(0);
  expect(Math.min(...sizes)).toBeGreaterThanOrEqual(12);
});
