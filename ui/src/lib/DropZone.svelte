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
  let near = $state(0);
  let target = $state('Unsorted');
  // Drawn off-screen into a window of Rimba's own (`?osr`): see-through outside the panel, with a
  // shadow when a compositor runs (Rust sets `glass` and the margins --pm-*).
  if (location.search.includes('osr')) document.documentElement.classList.add('osr');
  let caughtTimer2: ReturnType<typeof setTimeout> | undefined;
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
    const uri = dt.getData('text/uri-list').split('\n').map((l) => l.trim()).find((l) => l && !l.startsWith('#'));
    // A picture dragged by its own address (no <img> came with it) is saved as the picture.
    if (uri && /^(data:image\/|blob:)/i.test(uri)) return { kind: 'image', data: uri, title: '', names: '' };
    if (uri) {
      const text = doc?.querySelector('a')?.textContent?.replace(/\s+/g, ' ').trim() ?? '';
      return { kind: 'link', data: uri, title: text, names: '' };
    }
    // Anything else that carries text is kept as a quote (html without plain text too); only an
    // empty drop is refused.
    const text = dt.getData('text/plain') || doc?.body?.textContent?.replace(/\s+/g, ' ').trim() || '';
    return { kind: 'text', data: text, title: '', names: '' };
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
        near = 0;
      }),
      // A drag that Rust follows itself (a tab carried out of the sidebar, a card out of the Box,
      // a page picture while the pointer approaches) drives the glow and the wash from here.
      on('drop.near', (d) => (near = d.v)),
      on('drop.over', (d) => (over = d.on)),
      on('drop.target', (d) => (target = d.name)),
      on('drop.caught', () => {
        caught = false;
        requestAnimationFrame(() => (caught = true));
        clearTimeout(caughtTimer2);
        caughtTimer2 = setTimeout(() => (caught = false), 700);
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
  style:--near={near}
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
    <span class="drop__t">Drop to save</span>
    <span class="drop__s">{target}</span>
  </div>
</div>

<style>
  /* Opaque like the sidebar: an overlay view cannot be transparent. Rust clips the window to 16 px
     corners; the glow of the concept (a soft halo outside the panel) cannot leave the window, so
     it is drawn as an inner ring that strengthens as the item nears (`--near`). */
  :global(html), :global(body) { background: var(--glass-strong); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  .drop {
    position: absolute;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    display: grid;
    opacity: 0;
    transition: opacity var(--t-zone) var(--ease-out);
  }
  .drop.is-on { opacity: 1; }
  .drop__panel {
    position: relative;
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    border-radius: 16px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--s-2);
    padding: var(--s-3);
    text-align: center;
    color: var(--ink-2);
    transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out), box-shadow var(--t-hover) var(--ease-out);
    transform-origin: 100% 50%;
  }
  :global(html.glass) .drop__panel { box-shadow: var(--sh-float), inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line); }
  .drop__panel::before { content: ''; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 2px var(--moss), inset 0 0 28px var(--moss-glow); opacity: calc(var(--near, 0) * 0.75); pointer-events: none; }
  .drop__ring { position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 3px var(--moss); opacity: 0; pointer-events: none; }
  .drop__panel :global(svg) { transition: transform var(--t-zone) var(--ease-out); }
  /* The catch: a squash and a ring pulse (transform and opacity only). */
  .drop.is-caught .drop__panel { animation: catchSquash 340ms var(--ease-out) 1; }
  .drop.is-caught .drop__ring { animation: catchRing 480ms var(--ease-out) 1; }
  @keyframes catchSquash { 0%, 100% { transform: none; } 30% { transform: scale(1.07, 0.93); } 70% { transform: scale(0.98, 1.03); } }
  @keyframes catchRing { 0% { opacity: 0; transform: scale(0.96); } 30% { opacity: 0.9; transform: none; } 100% { opacity: 0; transform: scale(1.1); } }
  @media (prefers-reduced-motion: reduce) {
    .drop.is-caught .drop__panel { animation: none; }
    .drop.is-caught .drop__ring { animation: catchFade 480ms var(--ease-out) 1; }
    @keyframes catchFade { 0% { opacity: 0.9; } 100% { opacity: 0; } }
  }
  .drop__t { font-size: var(--text-ui); font-weight: var(--w-bold); color: var(--ink); }
  .drop__s { font-size: var(--text-label); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .drop.is-over .drop__panel { background: var(--drop-over); color: var(--moss-ink); box-shadow: inset 0 0 0 2px var(--moss); }
  :global(html.glass) .drop.is-over .drop__panel { box-shadow: var(--sh-float), inset 0 0 0 2px var(--moss); }
  .drop.is-over .drop__panel :global(svg) { transform: translateY(3px); }
</style>
