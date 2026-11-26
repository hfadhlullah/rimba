<script lang="ts">
  import { onMount } from 'svelte';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import MiniCard from './MiniCard.svelte';
  import { on, send } from './bridge';
  import type { BoxItemInfo } from './messages';

  // The Shelf (DESIGN.md "Shelf"): the last six saves as small square cards under the tabs, a
  // "Shelf" toggle that collapses it to a slim grip in the footer, and "Box N" which opens the
  // Box. Collapsed, hovering the grip pulls the Shelf up as a peek; a click pins the peek open.
  // Rust keeps the collapsed state (it is remembered) and the items; this page draws them.
  let items = $state<BoxItemInfo[]>([]);
  let count = $state(0);
  let collapsed = $state(false);
  let landing = $state<number | null>(null); // the item that just landed
  let pulse = $state(false); // the grip pulses when something lands while it is collapsed
  let peek = $state(false);
  let pinned = $state(false); // the peek was pinned open by a click
  let opening = $state(false); // the cards fade in after the Shelf was opened

  let landTimer: ReturnType<typeof setTimeout> | undefined;
  let pulseTimer: ReturnType<typeof setTimeout> | undefined;
  let peekTimer: ReturnType<typeof setTimeout> | undefined;

  const slots = $derived(items.length ? 0 : 3); // empty outlines, until the first save

  function setCollapsed(on: boolean) {
    collapsed = on;
    peek = false;
    pinned = false;
    opening = !on;
    send('shelf.collapse', { on: on ? '1' : '0' });
  }

  function overGrip() {
    clearTimeout(peekTimer);
    peek = true;
  }

  function leavePeek() {
    if (pinned) return;
    clearTimeout(peekTimer);
    peekTimer = setTimeout(() => (peek = false), 260);
  }

  function gripClick() {
    pinned = !pinned;
    peek = pinned || peek;
    if (!pinned) leavePeek();
  }

  onMount(() => {
    const off = on('box.changed', (d) => {
      items = d.recent;
      count = d.count;
      collapsed = d.shelfCollapsed;
      if (d.added !== null) {
        landing = d.added;
        clearTimeout(landTimer);
        landTimer = setTimeout(() => (landing = null), 2000);
        if (d.shelfCollapsed) {
          // Pulse again even when the last one has not finished.
          pulse = false;
          requestAnimationFrame(() => (pulse = true));
          clearTimeout(pulseTimer);
          pulseTimer = setTimeout(() => (pulse = false), 1000);
        }
      }
    });
    return () => {
      off();
      clearTimeout(landTimer);
      clearTimeout(pulseTimer);
      clearTimeout(peekTimer);
    };
  });
</script>

<!-- The section only watches the pointer and Escape for the peek; its controls are the buttons. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class="shelf"
  class:is-collapsed={collapsed}
  class:is-peek={collapsed && peek}
  class:is-opening={opening}
  aria-labelledby="shelf-h"
  onmouseenter={() => collapsed && overGrip()}
  onmouseleave={() => collapsed && leavePeek()}
  onkeydown={(e) => {
    if (e.key === 'Escape' && collapsed && peek) {
      pinned = false;
      peek = false;
    }
  }}
>
  <div class="shelf__head">
    <h2 class="shelf__h" id="shelf-h">
      <button
        class="shelf__toggle"
        aria-expanded={!collapsed}
        title={collapsed ? 'Show the Shelf' : 'Collapse the Shelf'}
        onclick={() => setCollapsed(!collapsed)}
      >
        <span>Shelf</span>
        <ChevronDown size={16} strokeWidth={1.8} />
      </button>
    </h2>
    <button class="shelf__box" title="Open the Box, {count} {count === 1 ? 'item' : 'items'}" onclick={() => send('box.show')}>
      <span>Box</span>
      <span class="shelf__count num">{count}</span>
      <ChevronRight size={16} strokeWidth={1.7} />
    </button>
  </div>
  <ol class="shelf__grid" aria-label={items.length ? `Last ${items.length} saved` : 'Nothing saved yet'}>
    {#each items as item (item.id)}
      <li data-id={item.id}><MiniCard {item} landing={landing === item.id} /></li>
    {/each}
    {#each { length: slots } as _}
      <li class="is-empty" aria-hidden="true"></li>
    {/each}
  </ol>
</section>

{#if collapsed}
  <button
    class="shelf__handle"
    class:is-pulse={pulse}
    aria-expanded={peek}
    aria-label="Shelf, recent saves. Box has {count} {count === 1 ? 'item' : 'items'}"
    title="Hover to peek, click to keep open"
    onmouseenter={overGrip}
    onmouseleave={leavePeek}
    onfocus={overGrip}
    onblur={leavePeek}
    onclick={gripClick}
  >
    <span class="grip" aria-hidden="true"></span>
  </button>
{/if}

<style>
  .shelf {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding: var(--s-3) var(--s-1) var(--s-1);
    border-top: 1px solid var(--line);
    container-type: inline-size;
  }
  .shelf__head { display: flex; align-items: center; justify-content: space-between; padding-inline-start: var(--s-1); }
  .shelf__h { margin: 0; font-family: var(--font-display); font-weight: var(--w-regular); font-size: var(--text-shelf); line-height: 1; letter-spacing: -0.01em; }
  .shelf__toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--target);
    padding-inline: var(--s-1) var(--s-2);
    margin-inline-start: calc(var(--s-1) * -1);
    border-radius: var(--r-control);
    font: inherit;
    letter-spacing: inherit;
    color: var(--ink);
  }
  .shelf__toggle :global(svg) { color: var(--ink-2); transition: transform 280ms var(--ease-move); }
  .shelf.is-collapsed .shelf__toggle :global(svg) { transform: rotate(180deg); }
  .shelf__toggle:active, .shelf__box:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .shelf__toggle:hover { background: var(--well); transition: background-color var(--t-hover) var(--ease-out); }

  .shelf__box {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--target);
    padding-inline: var(--s-3) var(--s-2);
    margin-inline-end: calc(var(--s-1) * -1);
    border-radius: var(--r-control);
    color: var(--ink-2);
  }
  .shelf__box:hover { background: var(--well); color: var(--ink); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); }
  .shelf__count { color: var(--ink); }
  .num { font-variant-numeric: tabular-nums; }

  .shelf__grid { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(3, 1fr); gap: var(--s-2); }
  .shelf__grid li { position: relative; aspect-ratio: 1; min-width: 0; }
  .shelf__grid li.is-empty { border-radius: var(--r-thumb); box-shadow: inset 0 0 0 1px var(--line); }
  @container (max-width: 200px) { .shelf__grid { grid-template-columns: repeat(2, 1fr); } }

  /* Height snaps; only the cards fade and settle in when the Shelf opens. */
  .shelf.is-opening .shelf__grid { animation: shelfIn 240ms var(--ease-out) 1; }
  @keyframes shelfIn { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }
  @keyframes shelfFade { from { opacity: 0; } to { opacity: 1; } }

  /* Collapsed: the Shelf leaves the flow and becomes a panel that peeks up from the grip. */
  .shelf.is-collapsed {
    position: absolute;
    left: var(--s-2);
    right: var(--s-2);
    bottom: calc(var(--s-2) + 36px + var(--s-3) + 28px + var(--s-2));
    z-index: 2;
    border-top: 0;
    padding: var(--s-1) var(--s-2) var(--s-2);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line), var(--sh-float);
    opacity: 0;
    transform: translateY(14px);
    visibility: hidden;
    pointer-events: none;
    transition: opacity 220ms var(--ease-out), transform 220ms var(--ease-out), visibility 0s 220ms;
  }
  .shelf.is-collapsed.is-peek { opacity: 1; transform: none; visibility: visible; pointer-events: auto; transition: opacity 220ms var(--ease-out), transform 220ms var(--ease-out); }

  .shelf__handle { display: grid; min-height: 28px; place-items: center; border-radius: var(--r-control); flex-shrink: 0; }
  .grip { position: relative; width: 36px; height: 4px; border-radius: var(--r-pill); background: var(--control-line); transition: transform var(--t-hover) var(--ease-out); }
  .grip::after { content: ''; position: absolute; inset: 0; border-radius: inherit; background: var(--moss); opacity: 0; }
  .shelf__handle[aria-expanded='true'] .grip, .shelf__handle:focus-visible .grip, .shelf__handle:hover .grip { transform: scaleX(1.3); }
  .shelf__handle.is-pulse .grip::after { animation: gripPulse 900ms var(--ease-out) 1; }
  .shelf__handle.is-pulse .grip { animation: gripStretch 600ms var(--ease-move) 1; }
  @keyframes gripPulse { 0% { opacity: 0; } 25% { opacity: 1; } 100% { opacity: 0; } }
  @keyframes gripStretch { 0%, 100% { transform: none; } 40% { transform: scaleX(1.7); } }

  @media (prefers-reduced-motion: reduce) {
    .shelf.is-opening .shelf__grid { animation: shelfFade 160ms var(--ease-out) 1; }
    .shelf__toggle :global(svg) { transition: none; }
    .shelf.is-collapsed, .shelf.is-collapsed.is-peek { transform: none; transition: opacity 120ms var(--ease-out), visibility 0s; }
    .shelf__handle.is-pulse .grip { animation: none; }
    .shelf__toggle:active, .shelf__box:active { transform: none; }
  }
</style>
