import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';

const source = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8');

it('allows every frontend native command through the main window capability', () => {
  const capability = JSON.parse(source('../src-tauri/capabilities/main.json')) as { permissions: string[] };
  const allowed = new Set<string>();
  for (const permission of source('../src-tauri/permissions/commands.toml').split('[[permission]]')) {
    const id = permission.match(/identifier\s*=\s*"([^"]+)"/)?.[1];
    const commands = permission.match(/commands\.allow\s*=\s*(\[[^\]]*\])/)?.[1];
    if (id && commands && capability.permissions.includes(id)) {
      for (const command of JSON.parse(commands) as string[]) allowed.add(command);
    }
  }
  const commands = [...source('./service.ts').matchAll(/invoke(?:<[^>]*>)?\('([^']+)'/g)].map((match) => match[1]);
  expect(commands.length).toBeGreaterThan(20);
  expect(commands.filter((command) => !allowed.has(command))).toEqual([]);
});
