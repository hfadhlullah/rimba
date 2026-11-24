import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Built to static files; Rimba serves ui/dist at rimba://ui/. Relative base so the
// custom scheme works. Everything is bundled: no CDN, no web fonts at runtime.
export default defineConfig({
  plugins: [svelte()],
  base: './',
  build: {
    target: 'chrome120',
    outDir: 'dist',
    emptyOutDir: true,
    assetsInlineLimit: 0,
    modulePreload: false,
  },
});
