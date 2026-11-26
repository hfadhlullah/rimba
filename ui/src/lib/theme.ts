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

on('settings.changed', (d) => applyTheme(d.theme));
