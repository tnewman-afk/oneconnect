import '@testing-library/jest-dom/vitest';
import { vi } from 'vitest';

// jsdom doesn't implement viewport scrolling.
window.scrollTo = vi.fn();
