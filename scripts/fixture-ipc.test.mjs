// SPDX-License-Identifier: GPL-3.0-only
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fixtureRpc } from './lib/fixture-ipc.mjs';

async function withServer(handler, check) {
  const temporaryRoot = path.resolve(tmpdir());
  const directory = await mkdtemp(path.join(temporaryRoot, 'oc-ipc-test-'));
  const endpoint = process.platform === 'win32'
    ? `\\\\.\\pipe\\oc-ipc-test-${randomUUID()}`
    : path.join(directory, 'control.sock');
  const sockets = new Set();
  const server = createServer(socket => {
    sockets.add(socket);
    socket.on('close', () => sockets.delete(socket));
    socket.on('error', () => {});
    handler(socket);
  });
  try {
    server.listen(endpoint);
    await once(server, 'listening');
    await check(endpoint);
  } finally {
    for (const socket of sockets) socket.destroy();
    if (server.listening) await new Promise(resolve => server.close(resolve));
    assert.equal(path.dirname(path.resolve(directory)), temporaryRoot);
    assert(path.basename(directory).startsWith('oc-ipc-test-'));
    await rm(directory, { recursive: true, force: true });
  }
}

test('a framed response resolves and closes the client socket', { timeout: 5_000 }, async () => {
  let request;
  let closed;
  await withServer(socket => {
    closed = once(socket, 'close');
    let bytes = Buffer.alloc(0);
    socket.on('data', chunk => {
      bytes = Buffer.concat([bytes, chunk]);
      if (bytes.length < 4 || bytes.length < 4 + bytes.readUInt32BE(0)) return;
      request = JSON.parse(bytes.subarray(4).toString('utf8'));
      const response = Buffer.from(JSON.stringify({ ok: true, result: 'fixture response' }));
      const header = Buffer.alloc(4);
      header.writeUInt32BE(response.length);
      // Splitting the header also verifies incremental framing.
      socket.write(header.subarray(0, 2));
      setImmediate(() => socket.end(Buffer.concat([header.subarray(2), response])));
    });
  }, async endpoint => {
    const result = await fixtureRpc(endpoint, { action: 'snapshot' }, { timeoutMs: 1_000 });
    assert.deepEqual(request, { action: 'snapshot' });
    assert.deepEqual(result, { ok: true, result: 'fixture response' });
    await closed;
  });
});

test('close before a response header rejects without hanging', { timeout: 5_000 }, async () => {
  await withServer(socket => socket.end(), async endpoint => {
    await assert.rejects(fixtureRpc(endpoint, { action: 'snapshot' }, { timeoutMs: 1_000 }), /before a complete response/);
  });
});

test('a truncated response frame rejects without hanging', { timeout: 5_000 }, async () => {
  await withServer(socket => {
    const header = Buffer.alloc(4);
    header.writeUInt32BE(100);
    socket.end(Buffer.concat([header, Buffer.from('{"ok":')]));
  }, async endpoint => {
    await assert.rejects(fixtureRpc(endpoint, { action: 'snapshot' }, { timeoutMs: 1_000 }), /before a complete response/);
  });
});

test('an oversized response header is rejected immediately', { timeout: 5_000 }, async () => {
  await withServer(socket => {
    const header = Buffer.alloc(4);
    header.writeUInt32BE(2 * 1024 * 1024 + 1);
    socket.write(header);
  }, async endpoint => {
    await assert.rejects(fixtureRpc(endpoint, { action: 'snapshot' }, { timeoutMs: 1_000 }), /Invalid fixture IPC frame/);
  });
});

test('a silent server times out and the client socket closes', { timeout: 5_000 }, async () => {
  let closed;
  await withServer(socket => {
    closed = once(socket, 'close');
    socket.resume();
  }, async endpoint => {
    await assert.rejects(fixtureRpc(endpoint, { action: 'snapshot' }, { timeoutMs: 50 }), /Fixture IPC timeout/);
    await closed;
  });
});
