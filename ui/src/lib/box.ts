// Shared helpers for saved things (the Shelf now, the Box page in the next half).
import type { BoxItemInfo } from './messages';

export function kindLabel(it: BoxItemInfo): string {
  return { image: 'Picture', link: 'Link', quote: 'Quote', page: 'Page', file: 'File' }[it.kind] ?? 'Item';
}

/** What an item is called: a quote is its text, the rest their title, else the host. */
export function itemTitle(it: BoxItemInfo): string {
  if (it.kind === 'quote' && it.text) return it.text;
  return it.title || it.host || kindLabel(it);
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(bytes < 10 * 1024 * 1024 ? 1 : 0)} MB`;
}

/** The accessible name of a card: the kind, what it is, and where it came from. */
export function itemLabel(it: BoxItemInfo): string {
  const from = it.host ? `, from ${it.host}` : '';
  const size = it.kind === 'file' ? `, ${fileSize(it.fileSize)}` : '';
  return `${kindLabel(it)}: ${itemTitle(it)}${from}${size}`;
}
