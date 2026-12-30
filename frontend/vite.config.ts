import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { VitePWA } from 'vite-plugin-pwa';
import path from 'path';

// Set both to run a second copy next to another one.
const port = Number(process.env.WEB_PORT ?? 5185);
const api = Number(process.env.API_PORT ?? 3103);
// The online server: `cargo run -p rage-server -- --port 3103`.
const proxy = { '/api': { target: `http://127.0.0.1:${api}`, ws: true, xfwd: true } };

export default defineConfig({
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
        start_url: '/',
        display: 'standalone',
        theme_color: '#d5dce4',
        background_color: '#d5dce4',
        icons: [
          { src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
          { src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
          { src: '/icon-maskable-512.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
          { src: '/favicon.svg', sizes: 'any', type: 'image/svg+xml' },
        ],
      },
      workbox: {
        globPatterns: ['**/*.{js,css,html,wasm,png,svg,woff2}'],
        globIgnores: ['social.png'],
        navigateFallback: '/index.html',
        // Never answered from the cache. A party link needs the server anyway, so it always opens the newest version.
        navigateFallbackDenylist: [/^\/api(\/|$)/, /^\/party(\/|$)/],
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
  },
});
