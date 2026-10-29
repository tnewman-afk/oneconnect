import { beforeEach, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { subscribe } from './service';

vi.mock('@tauri-apps/api/core', () => ({
  isTauri: () => true,
  invoke: vi.fn(),
  Channel: class { onmessage = () => {}; },
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./i18n', () => ({ t: (key: string) => key }));

beforeEach(() => { vi.mocked(invoke).mockReset(); });

it('cancels the native stream even when unmounted before registration finishes', async () => {
  let registered!: () => void;
  vi.mocked(invoke).mockImplementation((command) => command === 'subscribe_service'
    ? new Promise<void>((resolve) => { registered = resolve; })
    : Promise.resolve());
  const onFrame = vi.fn();
  const stop = subscribe(onFrame);
  const args = vi.mocked(invoke).mock.calls[0][1] as Record<string, unknown>;
  stop();
  stop();
  expect(invoke).toHaveBeenCalledTimes(1);
  registered();
  await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith('unsubscribe_service', { subscriptionId: args.subscriptionId }));
  expect(invoke).toHaveBeenCalledTimes(2);
  (args.channel as { onmessage: (frame: unknown) => void }).onmessage({ type: 'unavailable' });
  expect(onFrame).not.toHaveBeenCalled();
});

it('uses different subscription IDs for replacement effects', () => {
  vi.mocked(invoke).mockResolvedValue(undefined);
  const first = subscribe(vi.fn());
  const second = subscribe(vi.fn());
  const calls = vi.mocked(invoke).mock.calls;
  expect((calls[0][1] as Record<string, unknown>).subscriptionId).not.toBe((calls[1][1] as Record<string, unknown>).subscriptionId);
  first();
  second();
});
