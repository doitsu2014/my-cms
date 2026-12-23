import path from 'node:path';
import { playwright } from '@vitest/browser-playwright';
import { defineConfig } from 'vitest/config';

// For what jsdom cannot prove: real key presses, focus and layout.
export default defineConfig({
  // Loaded on demand. Found late, Vite would reload the page in the middle of a test.
  optimizeDeps: { include: ['editor-prose > mermaid'] },
  test: {
    include: ['src/**/*.browser.test.tsx'],
    globals: true,
    setupFiles: ['@testing-library/jest-dom/vitest'],
    browser: {
      enabled: true,
      headless: true,
      screenshotFailures: false,
      provider: playwright(),
      instances: [{ browser: 'chromium' }],
    },
  },
  resolve: {
    alias: {
      '@': path.resolve(import.meta.dirname, './src'),
    },
  },
});
