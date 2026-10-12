// SPDX-License-Identifier: GPL-3.0-only
// Disposable integration fixtures only. Production IPC verifies server credentials in Rust.
import { connect } from 'node:net';

export function fixtureRpc(endpoint, request, { timeoutMs = 10_000, maxFrameBytes = 2 * 1024 * 1024 } = {}) {
  return new Promise((resolve, reject) => {
    const data = Buffer.from(JSON.stringify(request));
    if (!data.length || data.length > maxFrameBytes) {
      reject(new Error('Invalid fixture IPC request size'));
      return;
    }
    const socket = connect(endpoint);
    let settled = false;
    let bytes = Buffer.alloc(0);
    const timer = setTimeout(() => finish(new Error('Fixture IPC timeout')), timeoutMs);

    function finish(error, result) {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      if (error) reject(error);
      else resolve(result);
    }

    socket.on('error', error => finish(error));
    socket.on('end', () => finish(new Error('Fixture IPC ended before a complete response')));
    socket.on('close', () => finish(new Error('Fixture IPC closed before a complete response')));
    socket.on('connect', () => {
      const size = Buffer.alloc(4);
      size.writeUInt32BE(data.length);
      socket.write(Buffer.concat([size, data]));
    });
    socket.on('data', chunk => {
      if (settled) return;
      if (bytes.length + chunk.length > maxFrameBytes + 4) {
        finish(new Error('Invalid fixture IPC frame'));
        return;
      }
      bytes = Buffer.concat([bytes, chunk]);
      if (bytes.length < 4) return;
      const size = bytes.readUInt32BE(0);
      if (!size || size > maxFrameBytes) {
        finish(new Error('Invalid fixture IPC frame'));
        return;
      }
      if (bytes.length < 4 + size) return;
      try {
        const result = JSON.parse(bytes.subarray(4, 4 + size).toString('utf8'));
        if (result?.ok !== true) throw new Error(result?.error || 'Fixture command failed');
        finish(null, result);
      } catch (error) {
        finish(error);
      }
    });
  });
}
