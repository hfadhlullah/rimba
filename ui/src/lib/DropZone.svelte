<script lang="ts">
  import { onMount } from 'svelte';
  import Inbox from '@lucide/svelte/icons/inbox';
  import { on, send } from './bridge';

  // The right-edge zone. Rust shows this view when a drag reaches the page; the browser's
  // own `drop` event delivers the item and Rust saves it in the Box. On a drop the panel plays a
  // catch (a squash and a ring pulse) and Rust keeps the zone a moment so it can finish.
  let shown = $state(false);
  let over = $state(false);
  let caught = $state(false);
  let caughtTimer: ReturnType<typeof setTimeout> | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  type Kind = 'image' | 'link' | 'text' | 'file';
  type Item = { kind: Kind; data: string; title: string; names: string };

  // What the bridge accepts per kind: a picture can be a data: address with its pixels inside.
  const LIMIT: Record<Kind, number> = { image: 2_000_000, link: 8192, text: 20_000, file: 0 };

  function classify(dt: DataTransfer): Item {
    // A dragged image carries its pixels as a File as well as an <img> tag: the tag says
    // what it is, so check it before files. The page's own text for it (alt) is the title.
    const html = dt.getData('text/html');
    const doc = html ? new DOMParser().parseFromString(html, 'text/html') : null;
    const img = doc?.querySelector('img');
    const src = img?.getAttribute('src');
    if (img && src) return { kind: 'image', data: src, title: img.getAttribute('alt') ?? '', names: '' };
    if (dt.files && dt.files.length > 0) {
      // The names only cross-check what Rust read from the drag itself; the paths never come from here.
      return { kind: 'file', data: '', title: '', names: Array.from(dt.files).map((f) => f.name).join('\n') };
    }
    const uri = dt.getData('text/uri-list').split('\n').find((l) => l && !l.startsWith('#'));
    if (uri) {
      const text = doc?.querySelector('a')?.textContent?.replace(/\s+/g, ' ').trim() ?? '';
      return { kind: 'link', data: uri.trim(), title: text, names: '' };
    }
    return { kind: 'text', data: dt.getData('text/plain'), title: '', names: '' };
  }

  function arm() {
    // A drag cannot be cancelled from here, so fall back to hiding after a quiet spell.
    clearTimeout(timer);
    timer = setTimeout(() => send('drop.hide'), 8000);
  }

  function ondrop(e: DragEvent) {
    e.preventDefault();
    over = false;
    clearTimeout(timer);
    if (!e.dataTransfer) return;
    const { kind, data, title, names } = classify(e.dataTransfer);
    if (kind !== 'file' && data.length > LIMIT[kind]) {
      send('log', { msg: `drop refused: ${kind} of ${data.length} characters` });
      return;
    }
    send('drop.item', { kind, data, title: title.slice(0, 300), names });
    // The catch: the zone stays for it (Rust hides the window after ~500 ms).
    caught = false;
    requestAnimationFrame(() => (caught = true));
    clearTimeout(caughtTimer);
    caughtTimer = setTimeout(() => (caught = false), 700);
  }

  onMount(() => {
    const offs = [
      on('drop.show', () => {
        shown = true;
        arm();
      }),
      on('drop.hide', () => {
        shown = false;
        over = false;
      }),
    ];
    send('drop.ready');
    return () => offs.forEach((off) => off());
  });
</script>

<div
  class="drop"
  class:is-on={shown}
  class:is-over={over}
  class:is-caught={caught}
  role="region"
  aria-label="Drop to save"
  ondragenter={(e) => { e.preventDefault(); over = true; }}
  ondragover={(e) => { e.preventDefault(); over = true; arm(); }}
  ondragleave={() => (over = false)}
  ondrop={ondrop}
>
  <div class="drop__panel">
    <span class="drop__ring" aria-hidden="true"></span>
    <Inbox size={28} strokeWidth={1.5} />
    <span class="drop__t">Save</span>
    <span class="drop__s">Drop anything here</span>
  </div>
</div>

<style>
  /* Opaque like the sidebar: an overlay view cannot be transparent. */
  :global(html), :global(body) { background: var(--desk); }
  .drop {
    position: absolute;
    inset: 0;
    display: grid;
    opacity: 0;
    transition: opacity var(--t-zone) var(--ease-out);
  }
  .drop.is-on { opacity: 1; }
  .drop__panel {
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line), var(--sh-float);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--s-2);
    padding: var(--s-3);
    text-align: center;
    color: var(--ink-2);
    transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out), box-shadow var(--t-hover) var(--ease-out);
  }
  .drop__panel { position: relative; transform-origin: 100% 50%; }
  .drop__ring { position: absolute; inset: 0; box-shadow: inset 0 0 0 3px var(--moss); opacity: 0; pointer-events: none; }
  /* The catch: a squash and a ring pulse (transform and opacity only). */
  .drop.is-caught .drop__panel { animation: catchSquash 420ms var(--ease-out) 1; }
  .drop.is-caught .drop__ring { animation: catchRing 560ms var(--ease-out) 1; }
  @keyframes catchSquash { 0% { transform: none; } 30% { transform: scale(0.94, 1.03); } 100% { transform: none; } }
  @keyframes catchRing { 0% { opacity: 0.9; transform: scale(0.9); } 100% { opacity: 0; transform: none; } }
  @media (prefers-reduced-motion: reduce) {
    .drop.is-caught .drop__panel { animation: none; }
    .drop.is-caught .drop__ring { animation: catchFade 560ms var(--ease-out) 1; }
    @keyframes catchFade { 0% { opacity: 0.9; } 100% { opacity: 0; } }
  }
  .drop__t { font-size: var(--text-ui); font-weight: var(--w-bold); color: var(--ink); }
  .drop__s { font-size: var(--text-label); }
  .drop.is-over .drop__panel { background: var(--drop-over); color: var(--moss-ink); box-shadow: inset 0 0 0 2px var(--moss), var(--sh-float); }
</style>
