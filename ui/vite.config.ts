import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { readFileSync } from 'node:fs';

// Rimba's version, shown in Settings → About, from the workspace Cargo.toml.
const version = /\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/.exec(readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8'))?.[1] ?? '';

// Built to static files; Rimba serves ui/dist at rimba://ui/. Relative base so the
// custom scheme works. Everything is bundled: no CDN, no web fonts at runtime.
export default defineConfig({
  plugins: [svelte()],
  define: { __RIMBA_VERSION__: JSON.stringify(version) },
  base: './',
  build: {
    target: 'chrome120',
    outDir: 'dist',
    emptyOutDir: true,
    assetsInlineLimit: 0,
    modulePreload: false,
  },
});
