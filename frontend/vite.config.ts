import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { VitePWA } from 'vite-plugin-pwa';
import path from 'path';

/** Where the app lives on its host, everywhere: the game's ID. */
const BASE = '/rage/';

// Set both to run a second copy next to another one.
const port = Number(process.env.WEB_PORT ?? 5185);
const api = Number(process.env.API_PORT ?? 3103);
// The online server: `RAGE_PORT=3103 cargo run -p rage-server`. It never sees the base.
const proxy = {
  [`${BASE}api`]: {
    target: `http://127.0.0.1:${api}`,
    ws: true,
    xfwd: true,
    rewrite: (path: string) => path.slice(BASE.length - 1),
  },
};

export default defineConfig({
  base: BASE,
  plugins: [
    react(),
    tailwindcss(),
    VitePWA({
      registerType: 'prompt',
      includeAssets: ['favicon.svg', 'apple-touch-icon.png'],
      manifest: {
        name: 'Rage',
        short_name: 'Rage',
        description: 'An unofficial fan version of the card game Rage: say how many tricks you will win.',
        id: BASE,
        start_url: BASE,
        scope: BASE,
        display: 'standalone',
        theme_color: '#d5dce4',
        background_color: '#d5dce4',
        icons: [
          { src: `${BASE}icon-192.png`, sizes: '192x192', type: 'image/png' },
          { src: `${BASE}icon-512.png`, sizes: '512x512', type: 'image/png' },
          { src: `${BASE}icon-maskable-512.png`, sizes: '512x512', type: 'image/png', purpose: 'maskable' },
          { src: `${BASE}favicon.svg`, sizes: 'any', type: 'image/svg+xml' },
        ],
      },
      workbox: {
        globPatterns: ['**/*.{js,css,html,wasm,png,svg,woff2}'],
        globIgnores: ['social.png'],
        // The other games on this host have caches too.
        cacheId: 'rage',
        navigateFallback: `${BASE}index.html`,
        // Never answered from the cache. A party link needs the server anyway, so it always opens the newest version.
        // So does a shared replay, which is not to be kept on the device either.
        navigateFallbackDenylist: [new RegExp(`^${BASE}(api|party|shared)(/|$)`)],
      },
    }),
  ],
  worker: { format: 'es' },
  resolve: {
    alias: { '@': path.resolve(import.meta.dirname, './src') },
  },
  server: { port, strictPort: true, proxy },
  preview: { port, strictPort: true, proxy },
  build: { target: 'esnext' },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: ['./src/setup-tests.ts'],
    include: ['src/**/*.test.{ts,tsx}'],
    css: false,
    // Vitest does not take it from `base`.
    env: { BASE_URL: BASE },
  },
});
