import { configDefaults, defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    environment: 'jsdom',
    globals: true,
    // These run in Chromium: `pnpm test:browser`.
    exclude: [...configDefaults.exclude, '**/*.browser.test.tsx'],
    coverage: {
      provider: 'v8',
      reporter: ['text-summary', ['lcov', { projectRoot: '../..' }]],
      include: ['src/**'],
    },
  },
});
