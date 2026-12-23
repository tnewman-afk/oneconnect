// SPDX-License-Identifier: GPL-3.0-only
// Installs and clears OneConnect only on an explicitly selected disposable test device.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { mkdir, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const exec = promisify(execFile);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const option = (name, fallback) => args.includes(name) ? args[args.indexOf(name) + 1] : fallback;
const adb = option('--adb', 'adb');
const serial = option('--serial', process.env.ANDROID_SERIAL);
assert(serial && !serial.startsWith('--') && !/\s/.test(serial), 'Pass --serial for a dedicated emulator or disposable test device.');
assert(args.includes('--disposable-device'), 'This test clears app.oneconnect.android data. Pass --disposable-device only for a test device.');
const apk = option('--apk', path.join(root, 'apps/android/app/build/outputs/apk/debug/app-debug.apk'));
const testApk = option('--test-apk', path.join(root, 'apps/android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk'));
const artifacts = path.join(root, '.artifacts', 'android-ui');
const screenshots = path.join(root, '.artifacts', 'android-screens');
const adbArgs = ['-s', serial];
const classes = ['InterfaceTest', 'DeviceToolsTest', 'GateTest', 'IdentityVaultTest', 'ReceivedFilesTest', 'ScreenshotTest', 'ShowcaseTest'].map(name => `app.oneconnect.android.${name}`).join(',');
const runAdb = (...parameters) => exec(adb, [...adbArgs, ...parameters], { timeout: 30_000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });

await mkdir(artifacts, { recursive: true });
await mkdir(screenshots, { recursive: true });
await Promise.all([
  ...['result.json', 'instrumentation.txt', 'failure.txt'].map(name => path.join(artifacts, name)),
  ...['android-main-dark.png', 'android-main-light.png'].map(name => path.join(screenshots, name)),
].map(file => rm(file, { force: true })));
let instrumentation = '';
try {
  // A freshly booted CI emulator can take well over 30 seconds to install the debug APK.
  for (const file of [apk, testApk]) {
    await exec(adb, [...adbArgs, 'install', '-r', file], { timeout: 180_000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });
  }
  const cleared = await runAdb('shell', 'pm', 'clear', 'app.oneconnect.android');
  assert.equal(cleared.stdout.trim(), 'Success', 'The disposable app data must be cleared before screenshots and identity tests.');
  const result = await exec(adb, [...adbArgs, 'shell', 'am', 'instrument', '-w', '-r', '-e', 'class', classes,
    'app.oneconnect.android.test/androidx.test.runner.AndroidJUnitRunner'], { timeout: 600_000, maxBuffer: 16 * 1024 * 1024, windowsHide: true });
  instrumentation = `${result.stdout}\n${result.stderr}`;
  await writeFile(path.join(artifacts, 'instrumentation.txt'), instrumentation);
  // am instrument can exit zero when JUnit reports failures; assert the runner's result too.
  assert.doesNotMatch(instrumentation, /FAILURES!!!|INSTRUMENTATION_FAILED|INSTRUMENTATION_RESULT: shortMsg=|Process crashed/i);
  const tests = Number(instrumentation.match(/\bOK \((\d+) tests\)/)?.[1]);
  assert(tests >= 32, 'All selected UI, device, gate, identity, provider and screenshot tests must pass.');
  const captured = [];
  for (const name of ['android-main-dark.png', 'android-main-light.png']) {
    const output = await exec(adb, [...adbArgs, 'exec-out', 'run-as', 'app.oneconnect.android', 'cat', `files/test-screens/${name}`],
      { encoding: 'buffer', timeout: 30_000, maxBuffer: 32 * 1024 * 1024, windowsHide: true });
    const png = output.stdout;
    assert(png.length > 24 && png.subarray(0, 8).equals(Buffer.from('89504e470d0a1a0a', 'hex')) && png.subarray(12, 16).toString('ascii') === 'IHDR', `${name} must be a PNG, not shell error output.`);
    const width = png.readUInt32BE(16);
    const height = png.readUInt32BE(20);
    assert(width > 0 && height > 0, `${name} must have valid dimensions.`);
    await writeFile(path.join(screenshots, name), png);
    captured.push({ name, width, height, bytes: png.length, sha256: createHash('sha256').update(png).digest('hex') });
  }
  assert.notEqual(captured[0].sha256, captured[1].sha256, 'Dark and light screenshots must show different rendered output.');
  await writeFile(path.join(artifacts, 'result.json'), `${JSON.stringify({ passed: true, tests, screenshots: captured, at: new Date().toISOString() }, null, 2)}\n`);
  console.log(`PASS: ${tests} Android UI, device, gate, Keystore, provider and screenshot tests. Dark and light PNGs saved.`);
} catch (error) {
  if (!instrumentation && typeof error.stdout === 'string') instrumentation = `${error.stdout}\n${error.stderr || ''}`;
  await writeFile(path.join(artifacts, 'failure.txt'), `${error.message}\n${instrumentation}`);
  console.error(error.message);
  process.exitCode = 1;
} finally {
  await runAdb('shell', 'am', 'force-stop', 'app.oneconnect.android').catch(() => {});
}
