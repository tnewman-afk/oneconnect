import { spawnSync } from 'node:child_process';
import { mkdir, copyFile, chmod } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const desktop = fileURLToPath(new URL('..', import.meta.url));
const repository = path.resolve(desktop, '../..');
const cargo = process.env.CARGO || 'cargo';
const target = process.env.TAURI_ENV_TARGET_TRIPLE;
const result = spawnSync(cargo, ['build', '--locked', '--release', '-p', 'oneconnect-daemon', ...(target ? ['--target', target] : [])], { cwd: repository, stdio: 'inherit', shell: false });
if (result.error) { console.error(`Could not run Cargo: ${result.error.message}`); process.exit(1); }
if (result.status !== 0) process.exit(result.status ?? 1);
const filename = process.platform === 'win32' ? 'oneconnect-daemon.exe' : 'oneconnect-daemon';
const targetRoot = path.resolve(repository, process.env.CARGO_TARGET_DIR ?? 'target');
const source = path.join(targetRoot, ...(target ? [target] : []), 'release', filename);
const destination = path.join(desktop, 'src-tauri', 'binaries', filename);
await mkdir(path.dirname(destination), { recursive: true });
await copyFile(source, destination);
if (process.platform !== 'win32') await chmod(destination, 0o755);
console.log('OneConnect connection service prepared.');
