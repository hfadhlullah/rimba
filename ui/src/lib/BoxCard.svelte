<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import FileText from '@lucide/svelte/icons/file-text';
  import type { BoxItemInfo } from './messages';
  import { fileSize, itemLabel, itemTitle } from './box';
  import { glyphColor, letterOf } from './glyph';

  // One card of the Box (DESIGN.md "Box": masonry cards, radius 12). The card is one button:
  // Enter or a click opens it, M or the context-menu key moves it, Delete removes it. The × is a
  // mouse affordance (it is not a tab stop; Delete is the keyboard's way).
  let {
    item,
    current,
    fresh = false,
    onopen,
    onmenu,
    onremove,
    onkey,
    ondragstart,
    ondragend
  }: {
    item: BoxItemInfo;
    current: boolean;
    fresh?: boolean;
    onopen: () => void;
    onmenu: (x: number, y: number) => void;
    onremove: () => void;
    onkey: (e: KeyboardEvent) => void;
    ondragstart: (e: DragEvent) => void;
    ondragend: () => void;
  } = $props();

  const ratio = $derived(item.imageW > 0 && item.imageH > 0 ? `${item.imageW} / ${item.imageH}` : '4 / 3');
  const ext = $derived((item.title.split('.').length > 1 ? item.title.split('.').pop() : 'file')!.slice(0, 5).toUpperCase());

  function menu(e: MouseEvent) {
    e.preventDefault();
    // The context-menu key has no pointer: open the picker at the card.
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    if (e.clientX === 0 && e.clientY === 0) onmenu(r.left + 24, r.top + 24);
    else onmenu(e.clientX, e.clientY);
  }
</script>

<div class="cardwrap" data-card={item.id} role="presentation">
  <button
    class="card card--{item.kind}"
    class:is-new={fresh}
    data-id={item.id}
    data-kind={item.kind}
    tabindex={current ? 0 : -1}
    draggable="true"
    aria-haspopup="menu"
    aria-keyshortcuts="M Delete"
    aria-label={(fresh ? 'Just saved. ' : '') + itemLabel(item)}
    title={itemTitle(item)}
    onclick={onopen}
    oncontextmenu={menu}
    onkeydown={onkey}
    {ondragstart}
    {ondragend}
  >
    {#if item.kind === 'image' && item.image}
      <img src="rimba://ui/_box/{item.image}" width={item.imageW || 4} height={item.imageH || 3} style:aspect-ratio={ratio} alt="" draggable="false" loading="lazy" decoding="async" />
    {:else if item.kind === 'quote'}
      <span class="card__body">
        <span class="card__q">{item.text}</span>
        <span class="card__src"><span>{item.host || 'Quote'}</span></span>
      </span>
    {:else if item.kind === 'file'}
      <span class="card__body">
        <span class="card__file">
          <FileText size={28} strokeWidth={1.5} />
          <span class="card__ttl">{item.title}</span>
        </span>
        <span class="card__src"><span>{ext}, {fileSize(item.fileSize)}</span></span>
      </span>
    {:else}
      {#if item.image}
        <img class="card__img" src="rimba://ui/_box/{item.image}" alt="" draggable="false" loading="lazy" decoding="async" />
      {:else}
        <span class="card__fallback"><span class="card__mark" style:--c={glyphColor(item.url)}>{letterOf(item.url, item.title)}</span></span>
      {/if}
      <span class="card__body">
        <span class="card__ttl">{item.title || item.host}</span>
        <span class="card__src"><span>{item.host}</span></span>
      </span>
    {/if}
  </button>
  <button class="card__x" tabindex="-1" aria-label="Remove {itemTitle(item)}" title="Remove (Delete)" onclick={onremove}>
    <X size={14} strokeWidth={1.9} />
  </button>
</div>

<style>
  .cardwrap { position: relative; }
  .card {
    position: relative;
    display: block;
    width: 100%;
    border-radius: var(--r-card);
    overflow: hidden;
    background: var(--chip);
    color: var(--ink);
    box-shadow: var(--sh-card);
    cursor: pointer;
    text-align: start;
  }
  .card:active { transform: scale(.98); transition: transform var(--t-press) var(--ease-out); }
  .card.is-new { box-shadow: 0 0 0 2px var(--moss), var(--sh-card); }
  .card--image { background: var(--skeleton); }
  .card--image img { display: block; width: 100%; height: auto; }
  .card--image::after { content: ''; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px var(--img-line); pointer-events: none; }
  .card__body { padding: var(--s-3) var(--s-4) var(--s-4); display: grid; gap: var(--s-2); }
  .card__img { display: block; width: 100%; aspect-ratio: 16 / 10; object-fit: cover; }
  .card__ttl { font-size: var(--text-body); font-weight: var(--w-bold); line-height: 1.3; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
  .card__src { display: flex; align-items: center; gap: var(--s-2); font-size: var(--text-label); color: var(--ink-2); min-width: 0; }
  .card__src span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card--quote .card__body { padding: var(--s-5) var(--s-4) var(--s-4); gap: var(--s-4); }
  .card__q { font-family: var(--font-display); font-size: var(--text-card-q); line-height: 1.12; letter-spacing: -0.005em; display: -webkit-box; -webkit-line-clamp: 9; line-clamp: 9; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
  .card__fallback { aspect-ratio: 16 / 10; display: grid; place-items: center; background: var(--well); }
  .card__mark { display: grid; place-items: center; width: 40px; height: 40px; border-radius: 12px; background: var(--c); color: var(--on-moss); font-size: 1.25rem; font-weight: var(--w-bold); line-height: 1; }
  .card--file .card__file { display: flex; align-items: center; gap: var(--s-3); min-width: 0; }
  .card--file .card__file :global(svg) { color: var(--ink-2); }
  .card--file .card__ttl { min-width: 0; }
  @media (hover: hover) and (pointer: fine) {
    .card:hover .card__ttl, .card:hover .card__q { text-decoration: underline; text-decoration-thickness: 1px; text-underline-offset: 3px; }
    .card--image:hover img { opacity: 0.9; transition: opacity var(--t-hover) var(--ease-out); }
  }

  .card__x {
    position: absolute;
    top: var(--s-2);
    right: var(--s-2);
    z-index: 1;
    width: 28px;
    height: 28px;
    border-radius: var(--r-pill);
    display: grid;
    place-items: center;
    background: var(--glass-strong);
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--glass-line), var(--sh-small);
    opacity: 0;
    transform: scale(0.9);
    transition: opacity var(--t-hover) var(--ease-out), transform var(--t-hover) var(--ease-out);
  }
  .card__x::before { content: ''; position: absolute; inset: -6px; } /* a larger hit area than it looks */
  .cardwrap:hover .card__x, .cardwrap:focus-within .card__x { opacity: 1; transform: none; }
  .card__x:active { transform: scale(.94); }
  @media (hover: hover) and (pointer: fine) { .card__x:hover { background: var(--chip); } }
  @media (prefers-reduced-motion: reduce) {
    .card__x { transform: none; }
    .card:active { transform: none; }
  }
</style>
