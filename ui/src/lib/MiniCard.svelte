<script lang="ts">
  import FileText from '@lucide/svelte/icons/file-text';
  import Check from '@lucide/svelte/icons/check';
  import { send } from './bridge';
  import type { BoxItemInfo } from './messages';
  import { itemLabel, itemTitle, kindLabel } from './box';

  // One of the Shelf's small square cards (DESIGN.md "Shelf"). A click opens the item: links and
  // pages in a new tab, the rest in the Box (Rust decides). `landing` plays the scale-in and the
  // moss ring that fades.
  let { item, landing = false }: { item: BoxItemInfo; landing?: boolean } = $props();

  const picture = $derived(item.image !== '');
</script>

<button
  class="mini mini--{picture ? 'image' : item.kind}"
  class:is-landing={landing}
  data-id={item.id}
  data-kind={item.kind}
  title={itemTitle(item)}
  aria-label={(landing ? 'Just saved. ' : '') + itemLabel(item)}
  onclick={() => send('box.open', { id: String(item.id) })}
>
  {#if picture}
    <img src="rimba://ui/_box/{item.image}" alt="" draggable="false" />
  {:else if item.kind === 'quote'}
    <span class="q">{item.text}</span>
    <span class="mini__src">{item.host || kindLabel(item)}</span>
  {:else if item.kind === 'file'}
    <FileText size={18} strokeWidth={1.6} />
    <span class="mini__ttl">{item.title}</span>
  {:else}
    <span class="mini__ttl">{item.title || item.host}</span>
    <span class="mini__src">{item.host}</span>
  {/if}
  {#if landing}<span class="mini__dot" aria-hidden="true"><Check size={10} strokeWidth={2.4} /></span>{/if}
</button>

<style>
  .mini {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    border-radius: var(--r-thumb);
    overflow: hidden;
    background: var(--chip);
    box-shadow: var(--sh-small);
    color: var(--ink);
    text-align: start;
  }
  .mini img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .mini::after { content: ''; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px var(--img-line); pointer-events: none; }
  .mini--quote, .mini--link, .mini--page, .mini--file { padding: var(--s-2); display: flex; flex-direction: column; justify-content: space-between; }
  .q { font-family: var(--font-display); font-size: 0.875rem; line-height: 1.05; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .mini__src { font-size: var(--text-meta); color: var(--ink-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .mini__ttl { font-size: var(--text-meta); font-weight: var(--w-bold); line-height: 1.2; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
  .mini--file :global(svg) { color: var(--ink-2); }
  .mini:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .mini:hover img { opacity: 0.86; transition: opacity var(--t-hover) var(--ease-out); }

  /* Just saved: a 2 px moss ring and a round check dot for a few seconds (Shelf.svelte clears it). */
  .mini.is-landing { box-shadow: 0 0 0 2px var(--moss), var(--sh-small); }
  .mini__dot { position: absolute; top: 5px; inset-inline-end: 5px; width: 16px; height: 16px; border-radius: var(--r-pill); background: var(--moss); color: var(--on-moss); display: grid; place-items: center; }
  @media (prefers-reduced-motion: reduce) {
    .mini:active { transform: none; }
  }
</style>
