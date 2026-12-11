<script lang="ts">
  import { onMount } from 'svelte';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import SettingsIcon from '@lucide/svelte/icons/settings';
  import ArrowDownToLine from '@lucide/svelte/icons/arrow-down-to-line';
  import MiniCard from './MiniCard.svelte';
  import Downloads from './Downloads.svelte';
  import { on, send } from './bridge';
  import type { BoxItemInfo, Downloads as DownloadsMsg } from './messages';

  // The Shelf (DESIGN.md "Shelf"): the last six (or nine) saves as small square cards under the
  // tabs, a "Shelf" toggle that collapses it to a slim grip in the footer, and "Box N" which opens
  // the Box. Collapsed, hovering the grip pulls the Shelf up as a peek; a click on the grip opens
  // the Shelf again. The footer row (the gear, and the grip when collapsed) is drawn here too.
  // Rust keeps the collapsed state (it is remembered) and the items; this page draws them.
  // The downloads popup is open: Sidebar.svelte holds the sidebar out (it owns `sidebar.hold`).
  let { onhold = () => {} }: { onhold?: (on: boolean) => void } = $props();
  let items = $state<BoxItemInfo[]>([]);
  let count = $state(0);
  let collapsed = $state(false);
  let landing = $state<number | null>(null); // the item that just landed
  let pulse = $state(false); // the grip pulses when something lands while it is collapsed
  let bumped = $state(false); // the Box count is lit for a few seconds after a save
  let countPulse = $state(false);
  let peek = $state(false);
  let opening = $state(false); // the cards fade in after the Shelf was opened

  let landTimer: ReturnType<typeof setTimeout> | undefined;
  let bumpTimer: ReturnType<typeof setTimeout> | undefined;
  let grid: HTMLElement | undefined = $state();
  let handle: HTMLElement | undefined = $state();
  let pulseTimer: ReturnType<typeof setTimeout> | undefined;
  let peekTimer: ReturnType<typeof setTimeout> | undefined;

  const slots = $derived(items.length ? 0 : 3); // empty outlines, until the first save

  // The downloads button (right of the footer, once there is a download this session) and its popup.
  let dl = $state<DownloadsMsg>({ items: [], running: 0, unseen: 0, progress: null });
  let dlOpen = $state(false);
  let dlBtn: HTMLElement | undefined = $state();
  const RING = 2 * Math.PI * 14; // the progress ring's length (r = 14)

  function setDlOpen(on: boolean) {
    if (dlOpen === on) return;
    dlOpen = on;
    // The sidebar stays out while the popup is open.
    onhold(on);
    if (on) {
      peek = false;
      send('downloads.seen');
    }
  }

  // A press anywhere outside the popup and its button closes it.
  function outside(e: PointerEvent) {
    const t = e.target as HTMLElement | null;
    if (!t?.closest('.dl-pop') && !t?.closest('#downloadsBtn')) setDlOpen(false);
  }
  $effect(() => {
    if (!dlOpen) return;
    window.addEventListener('pointerdown', outside, true);
    return () => window.removeEventListener('pointerdown', outside, true);
  });

  const LANDED_MS = 6000; // the new tile and the count stay lit this long
  const AUTO_PEEK_MS = 1500; // a collapsed Shelf peeks this long to show where a save went
  const LEAVE_MS = 180;

  function setCollapsed(on: boolean) {
    collapsed = on;
    peek = false;
    opening = !on;
    send('shelf.collapse', { on: on ? '1' : '0' });
  }

  function overGrip() {
    clearTimeout(peekTimer);
    if (dlOpen) return; // the downloads popup sits where the peek would
    peek = true;
  }

  function leavePeek() {
    clearTimeout(peekTimer);
    peekTimer = setTimeout(() => (peek = false), LEAVE_MS);
  }

  // Where a saved item lands, in this window's coordinates: the first tile, or the grip when
  // the Shelf is collapsed. Rust flies the flyer there (`shelf.slot`).
  let lastSlot = '';
  function reportSlot() {
    const el = collapsed ? handle : grid?.querySelector<HTMLElement>('li');
    if (!el) return;
    const r = el.getBoundingClientRect();
    const v = [r.x, r.y, r.width, r.height].map(Math.round).join(',');
    if (v === lastSlot) return;
    lastSlot = v;
    send('shelf.slot', { x: String(Math.round(r.x)), y: String(Math.round(r.y)), w: String(Math.round(r.width)), h: String(Math.round(r.height)) });
  }

  $effect(() => {
    void collapsed;
    void items.length;
    void grid;
    void handle;
    requestAnimationFrame(reportSlot);
  });

  onMount(() => {
    const ro = new ResizeObserver(() => reportSlot());
    ro.observe(document.documentElement);
    const offDl = on('downloads', (d) => {
      dl = d;
      if (!d.items.length) setDlOpen(false);
      // A download that finishes while the list is open has been seen.
      else if (dlOpen && d.unseen) send('downloads.seen');
    });
    // The sidebar went away (not pinned, not expanded): the popup goes with it.
    const offLayout = on('layout', (d) => {
      if (!d.expanded && !d.pinned) setDlOpen(false);
    });
    const off = on('box.changed', (d) => {
      items = d.recent;
      count = d.count;
      collapsed = d.shelfCollapsed;
      if (d.added !== null) {
        landing = d.added;
        clearTimeout(landTimer);
        landTimer = setTimeout(() => (landing = null), LANDED_MS);
        bumped = true;
        clearTimeout(bumpTimer);
        bumpTimer = setTimeout(() => (bumped = false), LANDED_MS);
        if (d.shelfCollapsed) {
          // Pulse again even when the last one has not finished, and peek to show the landing.
          pulse = false;
          requestAnimationFrame(() => (pulse = true));
          clearTimeout(pulseTimer);
          pulseTimer = setTimeout(() => (pulse = false), 1000);
          peek = true;
          clearTimeout(peekTimer);
          peekTimer = setTimeout(() => (peek = false), AUTO_PEEK_MS);
        } else {
          countPulse = false;
          requestAnimationFrame(() => (countPulse = true));
          setTimeout(() => (countPulse = false), 600);
        }
      }
    });
    return () => {
      off();
      offDl();
      offLayout();
      ro.disconnect();
      clearTimeout(landTimer);
      clearTimeout(bumpTimer);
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
    if (e.key === 'Escape' && collapsed && peek) peek = false;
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
    <button class="shelf__box" data-anim="open" class:is-pulse={countPulse} title="Open the Box, {count} {count === 1 ? 'item' : 'items'}" onclick={() => send('box.show')}>
      <span>Box</span>
      <span class="shelf__count num" class:is-bumped={bumped}>{count}</span>
      <ChevronRight size={16} strokeWidth={1.7} />
    </button>
  </div>
  <ol bind:this={grid} class="shelf__grid" aria-label={items.length ? `Last ${items.length} saved` : 'Nothing saved yet'}>
    {#each items as item (item.id)}
      <li data-id={item.id}><MiniCard {item} landing={landing === item.id} /></li>
    {/each}
    {#each { length: slots } as _}
      <li class="is-empty" aria-hidden="true"></li>
    {/each}
  </ol>
</section>

<div class="side__foot">
  <button class="ib ib--sm" id="settingsBtn" aria-label="Settings" title="Settings (Ctrl+,)" onclick={() => send('settings.open')}>
    <SettingsIcon size={20} strokeWidth={1.8} />
  </button>
  {#if collapsed}
    <button
      bind:this={handle}
      class="shelf__handle"
      class:is-pulse={pulse}
      aria-expanded={peek}
      aria-label="Shelf, recent saves. Box has {count} {count === 1 ? 'item' : 'items'}"
      onmouseenter={overGrip}
      onmouseleave={leavePeek}
      onfocus={overGrip}
      onblur={leavePeek}
      onclick={() => setCollapsed(false)}
    >
      <span class="grip" aria-hidden="true"></span>
    </button>
  {/if}
  {#if dl.items.length}
    <button
      bind:this={dlBtn}
      class="ib ib--sm dl-btn"
      id="downloadsBtn"
      class:is-running={dl.running > 0}
      aria-label={dl.running ? `Downloads, ${dl.running} running` : 'Downloads'}
      aria-expanded={dlOpen}
      aria-haspopup="dialog"
      title="Downloads"
      onclick={() => setDlOpen(!dlOpen)}
    >
      <ArrowDownToLine size={20} strokeWidth={1.8} />
      {#if dl.running}
        <svg class="dl-ring" class:is-unknown={dl.progress === null} viewBox="0 0 32 32" aria-hidden="true">
          <circle cx="16" cy="16" r="14" pathLength={RING} stroke-dasharray={dl.progress === null ? `${RING * 0.25} ${RING}` : `${RING * dl.progress} ${RING}`} />
        </svg>
      {:else if dl.unseen && !dlOpen}
        <span class="dl-dot" aria-hidden="true"></span>
      {/if}
    </button>
  {/if}
</div>
{#if dlOpen && dl.items.length}
  <Downloads items={dl.items} onclose={() => { setDlOpen(false); dlBtn?.focus(); }} />
{/if}

<style>
  .shelf {
    flex-shrink: 0;
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    padding: var(--s-3) var(--s-1) var(--s-1);
    border-top: 1px solid var(--line);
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
  .shelf__count { display: inline-block; color: var(--ink); }
  .shelf__count.is-bumped { color: var(--moss-ink); font-weight: var(--w-bold); }
  .shelf__box.is-pulse .shelf__count { animation: countPulse 520ms var(--ease-move) 1; }
  @keyframes countPulse { 0%, 100% { transform: none; } 40% { transform: scale(1.35); } }
  .num { font-variant-numeric: tabular-nums; }

  .shelf__grid { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(3, 1fr); gap: var(--s-2); }
  .shelf__grid li { position: relative; aspect-ratio: 1; min-width: 0; }
  .shelf__grid li.is-empty { border-radius: var(--r-thumb); box-shadow: inset 0 0 0 1px var(--line); }
  /* Short window: one row, so the tab list keeps its room. (The concept's two-up rule for a sidebar
     under 230 px never applies here: Rimba's sidebar is 240 to 320 px.) */
  @media (max-height: 860px) {
    .shelf__grid li:nth-child(n+4) { display: none; }
  }

  /* Height snaps; only the cards fade and settle in when the Shelf opens. */
  .shelf.is-opening .shelf__grid { animation: shelfIn 240ms var(--ease-out) 1; }
  @keyframes shelfIn { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }
  @keyframes shelfFade { from { opacity: 0; } to { opacity: 1; } }

  /* Collapsed: the Shelf leaves the flow and becomes a panel that peeks up from the grip. */
  .shelf.is-collapsed {
    position: absolute;
    left: var(--s-2);
    right: var(--s-2);
    bottom: calc(36px + var(--s-3));
    z-index: 2;
    margin: 0;
    border-top: 0;
    padding: var(--s-1) var(--s-2) var(--s-2);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    opacity: 0;
    transform: translateY(14px);
    visibility: hidden;
    pointer-events: none;
    transition: opacity 220ms var(--ease-out), transform 220ms var(--ease-out), visibility 0s 220ms;
  }
  .shelf.is-collapsed.is-peek { opacity: 1; transform: none; visibility: visible; pointer-events: auto; transition: opacity 220ms var(--ease-out), transform 220ms var(--ease-out); }
  /* The concept's peek has no heading row: just the tiles and "Box N" on the right. */
  .shelf.is-collapsed .shelf__h { display: none; }
  .shelf.is-collapsed .shelf__head { justify-content: flex-end; }
  .shelf.is-collapsed + .side__foot { margin-top: auto; }

  /* The footer: the gear, and the grip in the middle when the Shelf is collapsed. */
  .side__foot { display: grid; grid-template-columns: 36px 1fr 36px; align-items: center; flex-shrink: 0; min-height: 36px; margin-top: calc(var(--s-1) * -1); }
  .ib--sm { position: relative; width: 32px; height: 32px; border-radius: var(--r-thumb); display: grid; place-items: center; color: var(--ink-2); }
  .ib--sm::before { content: ''; position: absolute; inset: -6px; }
  #settingsBtn :global(svg) { transition: transform 200ms var(--ease-out); }
  @media (hover: hover) and (pointer: fine) {
    #settingsBtn:hover { color: var(--ink); }
    #settingsBtn:hover :global(svg) { transform: rotate(45deg); }
  }
  /* The downloads button: the gear's twin on the right (column 3). */
  .dl-btn { grid-column: 3; color: var(--ink-2); }
  @media (hover: hover) and (pointer: fine) {
    .dl-btn:hover, .dl-btn[aria-expanded='true'] { color: var(--ink); background: var(--well); }
  }
  .dl-btn.is-running { color: var(--ink); }
  .dl-ring { position: absolute; inset: 0; width: 32px; height: 32px; transform: rotate(-90deg); pointer-events: none; }
  .dl-ring circle { fill: none; stroke: var(--moss); stroke-width: 2; stroke-linecap: round; transition: stroke-dasharray 240ms var(--ease-out); }
  .dl-ring.is-unknown { animation: dlSpin 1s linear infinite; }
  @keyframes dlSpin { from { transform: rotate(-90deg); } to { transform: rotate(270deg); } }
  .dl-dot { position: absolute; top: 4px; right: 4px; width: 6px; height: 6px; border-radius: 50%; background: var(--moss); box-shadow: 0 0 0 2px var(--sidebar-solid); }
  .shelf__handle { grid-column: 2; display: grid; min-height: 36px; place-items: center; border-radius: var(--r-control); }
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
    .shelf__handle.is-pulse .grip, .shelf__box.is-pulse .shelf__count { animation: none; }
    .shelf__toggle:active, .shelf__box:active { transform: none; }
    #settingsBtn:hover :global(svg) { transform: none; }
    .dl-ring.is-unknown { animation: none; }
  }
</style>
