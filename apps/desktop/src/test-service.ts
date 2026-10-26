import { vi } from 'vitest';
import type { ServiceResponse } from './model';
import type { ServiceState } from './use-service';

/** A controlled stand-in for useService(): per-control pending and errors. */
export function fakeService(run = vi.fn().mockResolvedValue({ ok: true } as ServiceResponse), options: { pending?: string[]; errors?: Record<string, string> } = {}): Pick<ServiceState, 'run' | 'pending' | 'errorFor'> & { run: ReturnType<typeof vi.fn> } {
  return {
    run,
    pending: (key: string) => options.pending?.includes(key) ?? false,
    errorFor: (key: string) => options.errors?.[key] ?? '',
  };
}
