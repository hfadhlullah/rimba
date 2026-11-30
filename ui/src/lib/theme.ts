// The chosen theme (Settings > Appearance) for every view of Rimba. Rust paints the value on
// <html data-theme> in the page it serves (so there is no flash of the wrong theme) and sends
// `settings.changed` to every view when it changes. `system` takes the attribute off, and the
// tokens follow `prefers-color-scheme`.

import { on } from './bridge';

export function applyTheme(value: string): void {
  const root = document.documentElement;
  if (value === 'light' || value === 'dark') root.dataset.theme = value;
  else delete root.dataset.theme;
}

/** The colour: `mono` sets `<html data-palette="mono">`, Green (the default tokens) clears it. */
export function applyPalette(value: string): void {
  const root = document.documentElement;
  if (value === 'mono') root.dataset.palette = 'mono';
  else delete root.dataset.palette;
}

on('settings.changed', (d) => {
  applyTheme(d.theme);
  applyPalette(d.palette);
});
