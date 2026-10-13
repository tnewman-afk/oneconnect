import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, renderHook } from '@testing-library/react';
import { useWindowMotion } from './use-window-motion';

afterEach(() => { cleanup(); vi.restoreAllMocks(); delete document.documentElement.dataset.motionPaused; });

describe('window motion lifecycle', () => {
  it('pauses when hidden and resumes on visibility without keeping a listener after unmount', () => {
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
    const { unmount } = renderHook(useWindowMotion);
    expect(document.documentElement.dataset.motionPaused).toBe('false');
    hidden.mockReturnValue(true);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(document.documentElement.dataset.motionPaused).toBe('true');
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(document.documentElement.dataset.motionPaused).toBe('false');
    unmount();
    hidden.mockReturnValue(true);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(document.documentElement.dataset.motionPaused).toBeUndefined();
  });

  it('restores the document attribute owned before this app mounted', () => {
    vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    document.documentElement.dataset.motionPaused = 'false';
    const { unmount } = renderHook(useWindowMotion);
    expect(document.documentElement.dataset.motionPaused).toBe('true');
    unmount();
    expect(document.documentElement.dataset.motionPaused).toBe('false');
  });
});
