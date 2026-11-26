// The look of a favorite without an icon: a letter on a site glyph colour (`--g-*` tokens, so
// light and dark both work). Used by the Favorites grid and the command bar's tiles.

const GLYPHS = ['code', 'sprout', 'play', 'globe', 'layers', 'tree', 'doc', 'note', 'chat', 'image', 'mail', 'cal', 'music'];

export function hostOf(url: string): string {
  try {
    return new URL(url).host.replace(/^www\./, '');
  } catch {
    return url;
  }
}

/** The letter shown on the tile: the first of the host, else of the name. */
export function letterOf(url: string, title: string): string {
  return (hostOf(url) || title).replace(/^[^a-z0-9]+/i, '').charAt(0).toUpperCase() || '·';
}

/** The CSS colour for a site: the same host always gets the same glyph colour. */
export function glyphColor(url: string): string {
  let h = 0;
  for (const c of hostOf(url)) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `var(--g-${GLYPHS[h % GLYPHS.length]})`;
}
