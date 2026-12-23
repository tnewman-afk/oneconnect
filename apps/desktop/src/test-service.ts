import { vi } from 'vitest';
import type { ServiceResponse } from './model';
import type { ServiceState } from './use-service';

/** A controlled stand-in for useService(): per-control pending and errors. */
export function fakeService(run = vi.fn().mockResolvedValue({ ok: true } as ServiceResponse), options: { pending?: string[]; errors?: Record<string, string> } = {}): Pick<ServiceState, 'run' | 'pending' | 'errorFor' | 'clearError'> & { run: ReturnType<typeof vi.fn> } {
  return {
    run,
    pending: (key: string) => options.pending?.includes(key) ?? false,
    errorFor: (key: string) => options.errors?.[key] ?? '',
    clearError: vi.fn(),
  };
}

/** Every export of ./service as a mock: `vi.mock('./service', async () => (await import('./test-service')).serviceMock())`. */
export function serviceMock() {
  return {
    nativeAvailable: true,
    subscribe: vi.fn(() => () => {}),
    snapshot: vi.fn(),
    perform: vi.fn(async (): Promise<ServiceResponse> => ({ ok: true })),
    selectFiles: vi.fn(),
    selectFolder: vi.fn(),
    selectFilesForGroup: vi.fn(),
    selectFileAsGuest: vi.fn(),
    sendDropped: vi.fn(),
    batchSnapshot: vi.fn(),
    cancelBatch: vi.fn(),
    readClipboard: vi.fn(),
    writeClipboard: vi.fn(),
    connectionAddresses: vi.fn(),
    networkReport: vi.fn(),
    openReceived: vi.fn(),
    openReceiveFolder: vi.fn(),
    openLink: vi.fn(),
    hostSettings: vi.fn(),
    setHostSettings: vi.fn(),
    quitApp: vi.fn(),
    onDrop: vi.fn(() => () => {}),
    onNavigate: vi.fn(() => () => {}),
    createPairingCode: vi.fn(),
    revokePairingCode: vi.fn(),
    publishLibraryFiles: vi.fn(),
    pcSettings: vi.fn(async () => ({ commands: [], folders: [] })),
    setPcSettings: vi.fn(async (settings: unknown) => settings),
    addSharedFolder: vi.fn(async () => ({ commands: [], folders: [] })),
    libraryPreview: vi.fn(),
  };
}
