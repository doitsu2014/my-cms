import { defineConfig, loadEnv } from '@rsbuild/core';
import { pluginReact } from '@rsbuild/plugin-react';

const { publicVars } = loadEnv();

export default defineConfig({
  html: {
    title: 'My-CMS Admin',
    // Set DaisyUI theme on the html element
    htmlAttrs: {
      'data-theme': 'emerald',
    },
    // Inject runtime config script before app scripts
    tags: [
      {
        tag: 'meta',
        attrs: { name: 'robots', content: 'noindex, nofollow' },
        head: true,
      },
      {
        tag: 'script',
        attrs: { src: '/config.js' },
        head: true,
        append: false, // Prepend to ensure config loads first
      },
    ],
  },
  server: {
    port: 3002,
    publicDir: {
      name: 'public',
    },
    // Dev only: backup routes have no CORS, so the browser calls /backup same-origin and rsbuild forwards it.
    // Use with PUBLIC_BACKUP_API_URL= (empty) in .env.local. Not applied to production builds.
    proxy: {
      '/backup': { target: 'http://127.0.0.1:8989', changeOrigin: true },
    },
  },
  resolve: {
    alias: {
      '@': './src',
    },
  },
  source: {
    // Expose PUBLIC_* environment variables to the client
    define: publicVars,
    // Pre-entry to load highlight.js globally before main app
    preEntry: ['./src/init-highlight.ts'],
  },
  plugins: [
    pluginReact(),
  ]
});
