<script lang="ts">
  import { onMount } from 'svelte';
  import Globe from '@lucide/svelte/icons/globe';
  import Link from '@lucide/svelte/icons/link';
  import { on } from './bridge';

  // The flyer window (DESIGN.md "Throw"): carries a dragged tab or card across the page, and a
  // saved item on its way into the Shelf. Rust moves the window; this page fills it: a tab chip
  // (icon and title), a picture, or a quote or link chip, with the concept's 3 px chip border.
  let kind = $state('tab');
  let title = $state('');
  let src = $state('');
  let note = $state(''); // "New window" while a tab is outside every Rimba window

  // Drawn off-screen into a window of Rimba's own (`?osr`): rounded and anti-aliased, with the
  // lifted item's shadow when a compositor runs (Rust sets `glass` and the margins --pm-*).
  if (location.search.includes('osr')) document.documentElement.classList.add('osr');

  onMount(() => {
    const off = on('flyer.show', (d) => {
      kind = d.kind;
      title = d.title;
      src = d.src;
      note = '';
    });
    const offNote = on('flyer.note', (d) => (note = d.text));
    return () => {
      off();
      offNote();
    };
  });
</script>

<div class="fly" class:is-pic={kind === 'image'} aria-hidden="true">
  {#if kind === 'image' && src}
    <img {src} alt="" draggable="false" />
  {:else if kind === 'tab'}
    {#if src}<img class="ic" {src} alt="" width="16" height="16" />{:else}<span class="ic ic--g"><Globe size={16} strokeWidth={1.8} /></span>{/if}
    <span class="t">{title || 'New tab'}</span>
    {#if note}<span class="note">{note}</span>{/if}
  {:else}
    <span class="ic ic--g"><Link size={16} strokeWidth={1.8} /></span>
    <span class="t">{title}</span>
  {/if}
</div>

<style>
  :global(html), :global(body) { background: var(--chip); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  .fly {
    position: absolute;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    border-radius: 8px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding-inline: 12px;
    background: var(--chip);
    color: var(--ink);
    box-shadow: inset 0 0 0 3px var(--chip), inset 0 0 0 4px var(--img-line);
    overflow: hidden;
  }
  :global(html.glass) .fly { box-shadow: var(--lift-shadow), inset 0 0 0 3px var(--chip), inset 0 0 0 4px var(--img-line); }
  :global(html.glass) .fly.is-pic { box-shadow: var(--lift-shadow), inset 0 0 0 3px var(--chip); }
  .fly.is-pic { padding: 0; box-shadow: inset 0 0 0 3px var(--chip); }
  .fly img:not(.ic) { width: 100%; height: 100%; object-fit: cover; display: block; }
  .ic { flex: 0 0 16px; width: 16px; height: 16px; border-radius: 3px; object-fit: contain; }
  .ic--g { display: grid; place-items: center; color: var(--ink-3); }
  .t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  /* Tear-out: where the tab will go, in the accent's ink (DESIGN.md "Split view and windows"). */
  .note { flex: none; font-size: 12px; line-height: 20px; padding-inline: 8px; border-radius: var(--r-pill); background: var(--moss-tint); color: var(--moss-ink); }
</style>
