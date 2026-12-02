import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { mockApi } from './mock/plugin.ts';

export default defineConfig(({ command }) => ({
  // Relative asset paths: the server serves the SPA at `/`, but this keeps the
  // build working from any path.
  base: './',
  plugins: [svelte(), command === 'serve' && !process.env.PREPSTICK_NO_MOCK ? mockApi() : null],
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    sourcemap: false,
    target: 'es2020',
    // Small, predictable output for embedding with rust-embed.
    assetsInlineLimit: 0,
    chunkSizeWarningLimit: 400,
  },
  server: {
    host: '127.0.0.1',
    port: 5173,
    // Point at a real Prep Stick server with PREPSTICK_PROXY=http://127.0.0.1:<port>
    proxy: process.env.PREPSTICK_PROXY
      ? { '/api': { target: process.env.PREPSTICK_PROXY, changeOrigin: true } }
      : undefined,
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts', 'mock/**/*.test.ts'],
  },
}));
