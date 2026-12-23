import { playwright } from '@vitest/browser-playwright';
import { defineConfig } from 'vitest/config';

// For what jsdom cannot prove: that a script did not run, that a diagram was drawn, and what
// the stylesheet looks like once applied.
export default defineConfig({
  // Loaded on demand. Found late, Vite would reload the page in the middle of a test.
  optimizeDeps: { include: ['mermaid'] },
  test: {
    include: ['src/**/*.browser.test.tsx'],
    globals: true,
    browser: {
      enabled: true,
      headless: true,
      screenshotFailures: false,
      provider: playwright(),
      instances: [{ browser: 'chromium' }],
    },
  },
});
