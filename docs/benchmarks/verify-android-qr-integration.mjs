// SPDX-License-Identifier: GPL-3.0-only
// Independently checks downloaded generated-fixture reports and actual PNGs.
import assert from 'node:assert/strict';
import { readFile, readdir, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import path from 'node:path';

assert(process.argv.length === 4, 'Use node verify-android-qr-integration.mjs ARTIFACT_DIRECTORY SOURCE_SHA.');
const directory = path.resolve(process.argv[2]);
const sourceRevision = process.argv[3];
assert(/^[a-f0-9]{40}$/.test(sourceRevision), 'Pass the full source revision from the matching Actions run.');
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
async function findFile(suffix) {
  const matches = [];
  async function walk(current) {
    for (const entry of await readdir(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) await walk(full);
      else if (entry.isFile() && full.replaceAll('\\', '/').endsWith(suffix)) matches.push(full);
    }
  }
  await walk(directory);
  assert.equal(matches.length, 1, `Expected one ${suffix}`);
  return matches[0];
}
const readJson = async suffix => JSON.parse(await readFile(await findFile(suffix), 'utf8'));
const ui = await readJson('android-ui/result.json');
assert.equal(ui.passed, true); assert(Number.isInteger(ui.tests) && ui.tests >= 30); assert.equal(ui.screenshots.length, 2);
const instrumentation = await readFile(await findFile('android-ui/instrumentation.txt'), 'utf8');
assert.match(instrumentation, new RegExp(`\\bOK \\(${ui.tests} tests\\)`));
assert.doesNotMatch(instrumentation, /FAILURES!!!|INSTRUMENTATION_FAILED|Process crashed/i);
assert.equal((instrumentation.match(/^INSTRUMENTATION_STATUS_CODE: 0$/gm) ?? []).length, ui.tests);
for (const shot of ui.screenshots) {
  const bytes = await readFile(await findFile(`android-screens/${shot.name}`));
  assert(bytes.subarray(0, 8).equals(Buffer.from('89504e470d0a1a0a', 'hex')));
  assert.equal(bytes.subarray(12, 16).toString('ascii'), 'IHDR');
  assert.equal(bytes.readUInt32BE(16), shot.width); assert.equal(bytes.readUInt32BE(20), shot.height);
  assert.equal(bytes.length, shot.bytes); assert.equal(hash(bytes), shot.sha256);
}
assert.notEqual(ui.screenshots[0].sha256, ui.screenshots[1].sha256);
const generated = Buffer.from(Array.from({ length: 256 * 1024 }, (_, index) => index % 251));
const expectedHash = hash(generated);
const rounds = [];
const identities = new Set();
const platforms = new Set();
for (let attempt = 1; attempt <= 3; attempt++) {
  const report = await readJson(`android-integration/repeat-${attempt}/result.json`);
  for (const flag of ['passed', 'matchingCodes', 'mutualApproval', 'androidSafQueueVerified', 'androidCollisionPreserved',
    'androidBatteryOptInVerified', 'androidBatteryWithdrawalVerified', 'androidConnectionReceiptVerified',
    'androidQrDecodeVerified', 'androidInvitationClaimVerified']) assert.equal(report[flag], true, `${flag} round ${attempt}`);
  assert.equal(report.bytesPerFile, generated.length);
  assert.equal(report.desktopToAndroidFiles, 1); assert.equal(report.androidToDesktopFiles, 2);
  assert.equal(report.desktopToAndroidBytes, generated.length); assert.equal(report.androidToDesktopBytes, generated.length * 2);
  assert.equal(report.sha256, expectedHash);
  const android = report.android;
  for (const flag of ['paired', 'batteryDefaultOff', 'batteryConsentVerified', 'inboundTextReceived', 'inboundTextCorrect',
    'inboundFileReceived', 'inboundCollisionPreserved', 'connectionReceiptVerified', 'qrDecodeVerified', 'invitationClaimVerified']) {
    assert.equal(android[flag], true, `${flag} round ${attempt}`);
  }
  identities.add(android.peerId);
  assert(['linux', 'win32'].includes(report.platform));
  platforms.add(report.platform === 'win32' ? 'Windows' : 'Linux');
  assert.equal(android.outboundStatus, 'complete');
  assert.equal(android.outboundSha256, expectedHash); assert.equal(android.inboundSha256, expectedHash);
  assert.equal(android.inboundBytes, generated.length); assert.equal(android.outboundBytes, generated.length);
  assert.equal(android.outboundFiles.length, 2);
  assert.deepEqual(android.outboundFiles.map(file => file.fileName).sort(), ['android-roundtrip.bin', 'android-second.bin']);
  for (const file of android.outboundFiles) {
    assert.equal(file.status, 'complete'); assert.equal(file.totalBytes, generated.length);
    assert.equal(file.transferredBytes, generated.length); assert.equal(file.sha256, expectedHash);
  }
  rounds.push({ attempt, at: report.at, sha256: report.sha256, qrDecodeVerified: true, invitationClaimVerified: true,
    connectionReceiptVerified: true, mutualApproval: true, batteryOptIn: true, batteryWithdrawal: true,
    controllerCompletionVerified: true, files: 3 });
}
assert.equal(identities.size, 3, 'Each round must use a fresh desktop identity.');
const summary = { passed: true, sourceRevision, uiTests: ui.tests, screenshots: ui.screenshots, rounds,
  freshPairings: 3, independentDesktopIdentities: identities.size, sha256VerifiedFiles: 9, bytesPerFile: generated.length,
  totalFileBytes: generated.length * 9, checkedAtUtc: new Date().toISOString(),
  limitations: `Generated QR decoder and claim flow with the ${[...platforms].join(' and ')} daemon. Physical camera scanning was not tested.` };
await writeFile(path.join(directory, 'verified-qr-receipts.json'), JSON.stringify(summary, null, 2) + '\n');
console.log(`ONECONNECT_QR_VERIFIED_RECEIPT ${JSON.stringify(summary)}`);
