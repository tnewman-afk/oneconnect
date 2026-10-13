import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import ConnectionAddresses from './ConnectionAddresses';
import * as service from './service';

vi.mock('./service', () => ({ connectionAddresses: vi.fn() }));
afterEach(() => { cleanup(); vi.resetAllMocks(); });

describe('native connection addresses', () => {
  it('copies the selected numeric address with the current service port', async () => {
    const user = userEvent.setup();
    const copy = vi.fn().mockResolvedValue(undefined);
    vi.mocked(service.connectionAddresses).mockResolvedValue(['192.168.1.4', '100.80.1.2']);
    const view = render(<ConnectionAddresses available port={53317} onCopy={copy} />);
    await user.click(await screen.findByRole('button', { name: 'Copy 100.80.1.2:53317' }));
    expect(copy).toHaveBeenLastCalledWith('100.80.1.2:53317');
    view.rerender(<ConnectionAddresses available port={53318} onCopy={copy} />);
    await user.click(screen.getByRole('button', { name: 'Copy 192.168.1.4:53318' }));
    expect(copy).toHaveBeenLastCalledWith('192.168.1.4:53318');
    expect(service.connectionAddresses).toHaveBeenCalledTimes(1);
  });

  it('hides stale addresses during service loss and ignores an older outstanding reply', async () => {
    let resolve!: (value: string[]) => void;
    vi.mocked(service.connectionAddresses).mockReturnValueOnce(new Promise((done) => { resolve = done; }));
    const copy = vi.fn().mockResolvedValue(undefined);
    const view = render(<ConnectionAddresses available port={53317} onCopy={copy} />);
    view.rerender(<ConnectionAddresses available={false} port={53317} onCopy={copy} />);
    await act(async () => { resolve(['192.168.1.4']); });
    expect(screen.queryByRole('button', { name: /^Copy / })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Refresh network addresses' })).toBeDisabled();
    vi.mocked(service.connectionAddresses).mockResolvedValueOnce(['192.168.2.8']);
    view.rerender(<ConnectionAddresses available port={60000} onCopy={copy} />);
    expect(await screen.findByRole('button', { name: 'Copy 192.168.2.8:60000' })).toBeEnabled();
    expect(screen.queryByText('192.168.1.4:60000')).not.toBeInTheDocument();
    expect(copy).not.toHaveBeenCalled();
  });

  it('offers explicit retry after native inventory fails without inventing an address', async () => {
    const user = userEvent.setup();
    vi.mocked(service.connectionAddresses).mockRejectedValueOnce(new Error('OS unavailable'));
    render(<ConnectionAddresses available port={53317} onCopy={vi.fn()} />);
    await screen.findByText('Couldn’t read this computer’s network addresses. Try again.');
    expect(screen.queryByRole('button', { name: /^Copy / })).not.toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Refresh network addresses' })).toBeEnabled());
    vi.mocked(service.connectionAddresses).mockResolvedValueOnce(['10.0.0.9']);
    await user.click(screen.getByRole('button', { name: 'Refresh network addresses' }));
    expect(await screen.findByRole('button', { name: 'Copy 10.0.0.9:53317' })).toBeEnabled();
    expect(service.connectionAddresses).toHaveBeenCalledTimes(2);
  });
});
