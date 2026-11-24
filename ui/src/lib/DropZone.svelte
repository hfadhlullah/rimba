<script lang="ts">
  import { onMount } from 'svelte';
  import Inbox from '@lucide/svelte/icons/inbox';
  import { on, send } from './bridge';

  // The right-edge zone. Rust shows this view when a drag reaches the page; the browser's
  // own `drop` event delivers the item. Phase 1 only logs what it gets (the Box is phase 5).
  let shown = $state(false);
  let over = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  type Kind = 'image' | 'link' | 'text' | 'file';

  function classify(dt: DataTransfer): { kind: Kind; data: string } {
    // A dragged image carries its pixels as a File as well as an <img> tag: the tag says
    // what it is, so check it before files.
    const html = dt.getData('text/html');
    const img = /<img[^>]+src=["']([^"']+)["']/i.exec(html);
    if (img) return { kind: 'image', data: img[1] };
    if (dt.files && dt.files.length > 0) {
      return { kind: 'file', data: Array.from(dt.files).map((f) => `${f.name} (${f.size} bytes, ${f.type || 'unknown'})`).join('; ') };
    }
    const uri = dt.getData('text/uri-list').split('\n').find((l) => l && !l.startsWith('#'));
    if (uri) return { kind: 'link', data: uri.trim() };
    return { kind: 'text', data: dt.getData('text/plain') };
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
    const { kind, data } = classify(e.dataTransfer);
    send('drop.item', { kind, data: data.slice(0, 2000) });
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
  role="region"
  aria-label="Drop to save"
  ondragenter={(e) => { e.preventDefault(); over = true; }}
  ondragover={(e) => { e.preventDefault(); over = true; arm(); }}
  ondragleave={() => (over = false)}
  ondrop={ondrop}
>
  <div class="drop__panel">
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
  .drop__t { font-size: var(--text-ui); font-weight: var(--w-bold); color: var(--ink); }
  .drop__s { font-size: var(--text-label); }
  .drop.is-over .drop__panel { background: var(--drop-over); color: var(--moss-ink); box-shadow: inset 0 0 0 2px var(--moss), var(--sh-float); }
</style>
