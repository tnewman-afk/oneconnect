// SPDX-License-Identifier: GPL-3.0-only
// Fixed generated-fixture paths only. Keep diagnostics available if uploads fail.
import { readFile } from 'node:fs/promises';
const paths = ['.artifacts/android-ui/failure.txt', ...[1, 2, 3].map(round => `.artifacts/android-integration/repeat-${round}/failure.txt`)];
for (const file of paths) {
  try {
    const contents = (await readFile(file, 'utf8')).slice(0, 20_000)
      .replace(/oneconnect:\/\/pair\/v1#[A-Za-z0-9_-]+/g, '[invitation redacted]')
      .replace(/ONECONNECT_PAIRING[^\r\n]*/g, '[pairing details redacted]')
      .replace(/\b\d{5} \d{5}\b/g, '[code redacted]');
    console.log(`Generated fixture diagnostic: ${file}\n${contents}`);
  } catch (error) { if (error.code !== 'ENOENT') throw error; }
}
