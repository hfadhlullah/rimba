<script lang="ts">
  import Plus from '@lucide/svelte/icons/plus';
  import TabRow from './TabRow.svelte';
  import { send } from './bridge';
  import type { TabInfo } from './messages';

  // The tab list under the address row (DESIGN.md "Tab row", motion: "reorder slot opens and
  // neighbours slide"). Rust owns the order; a drag shows its result at once and sends one
  // `tab.move` on release. Only transform and opacity animate; keyboard moves do not animate.
  // A row dragged onto the Favorites grid becomes a favorite (`fav.promote`); `grid` is the
  // grid's side of that (a slot opens under the pointer).
  type Grid = { tabStart(): void; tabEnd(): void; tabMove(x: number, y: number, listTop: number): boolean; tabDrop(): number | null };
  let { tabs, active, grid }: { tabs: TabInfo[]; active: number | null; grid?: Grid } = $props();

  type Drag = {
    id: number;
    pointer: number;
    x0: number;
    y0: number;
    started: boolean;
    onGrid: boolean; // over the Favorites grid: the list keeps its slot where it was
    index: number; // where the slot is, among the other rows
    height: number;
    width: number;
    top: number; // ghost position
    grab: number; // pointer offset inside the row
  };

  let list: HTMLElement | undefined = $state();
  let drag = $state<Drag | null>(null);
  let fadeTop = $state(false);
  let fadeBottom = $state(false);
  let cardOver = $state(false); // a card dragged from the Box is over the list

  type Row = { kind: 'tab'; tab: TabInfo } | { kind: 'slot' };

  // The rows as drawn: during a drag the lifted one leaves and a slot opens at `index`.
  const rows: Row[] = $derived.by(() => {
    if (!drag?.started) return tabs.map((tab): Row => ({ kind: 'tab', tab }));
    const others = tabs.filter((t) => t.id !== drag!.id).map((tab): Row => ({ kind: 'tab', tab }));
    others.splice(drag.index, 0, { kind: 'slot' });
    return others;
  });
  const lifted = $derived(drag?.started ? tabs.find((t) => t.id === drag!.id) : undefined);

  function rects(): Map<string, number> {
    const m = new Map<string, number>();
    list?.querySelectorAll<HTMLElement>('[data-tab], .tab-slot').forEach((el) => m.set(el.dataset.tab ?? 'slot', el.getBoundingClientRect().top));
    return m;
  }

  // FLIP: neighbours slide from where they were to where they are now.
  function flip(before: Map<string, number>) {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    list?.querySelectorAll<HTMLElement>('[data-tab]').forEach((el) => {
      const b = before.get(el.dataset.tab!);
      if (b == null) return;
      const dy = b - el.getBoundingClientRect().top;
      if (!dy) return;
      el.animate([{ transform: `translateY(${dy}px)` }, { transform: 'none' }], { duration: 200, easing: 'cubic-bezier(0.77, 0, 0.175, 1)' });
    });
  }

  function down(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest('.tab__x')) return;
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-tab]');
    if (!el) return;
    const r = el.getBoundingClientRect();
    drag = { id: +el.dataset.tab!, pointer: e.pointerId, x0: e.clientX, y0: e.clientY, started: false, onGrid: false, index: tabs.findIndex((t) => t.id === +el.dataset.tab!), height: r.height, width: r.width, top: r.top, grab: e.clientY - r.top };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up, { once: true });
    window.addEventListener('pointercancel', cancel, { once: true });
  }

  async function move(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.pointer) return;
    if (!drag.started) {
      if (Math.hypot(e.clientX - drag.x0, e.clientY - drag.y0) < 5) return;
      drag.started = true;
      grid?.tabStart();
    }
    drag.top = e.clientY - drag.grab;
    drag.onGrid = grid?.tabMove(e.clientX, e.clientY, list?.getBoundingClientRect().top ?? 0) ?? false;
    if (drag.onGrid) return;
    // Which gap is the pointer in? Compare with the midpoints of the rows still in the list.
    const others = Array.from(list?.querySelectorAll<HTMLElement>('[data-tab]') ?? []).filter((el) => +el.dataset.tab! !== drag!.id);
    const slot = list?.querySelector<HTMLElement>('.tab-slot');
    let idx = others.findIndex((el) => {
      const b = el.getBoundingClientRect();
      return e.clientY < b.top + b.height / 2;
    });
    if (idx < 0) idx = others.length;
    if (slot && !others.length) idx = 0;
    if (idx !== drag.index) {
      const before = rects();
      drag.index = idx;
      await Promise.resolve();
      requestAnimationFrame(() => flip(before));
    }
  }

  function finish() {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointercancel', cancel);
    grid?.tabEnd();
  }

  let suppressClick = false;
  function up() {
    const at = grid?.tabDrop() ?? null;
    finish();
    const d = drag;
    drag = null;
    if (!d?.started) return;
    suppressClick = true;
    setTimeout(() => (suppressClick = false), 0);
    if (d.onGrid && at !== null) {
      send('fav.promote', { tab: String(d.id), at: String(at) });
      return;
    }
    const from = tabs.findIndex((t) => t.id === d.id);
    if (from !== d.index) send('tab.move', { id: String(d.id), to: String(d.index) });
  }

  function cancel() {
    finish();
    drag = null;
  }

  // A card dragged here from the Box opens as a tab (`box.tab`); a drag of anything else is not accepted.
  const isCard = (e: DragEvent) => !!e.dataTransfer?.types.includes('application/x-rimba-box');

  function cardDragOver(e: DragEvent) {
    if (!isCard(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
    cardOver = true;
  }

  function cardDrop(e: DragEvent) {
    if (!isCard(e)) return;
    e.preventDefault();
    cardOver = false;
    const id = e.dataTransfer?.getData('application/x-rimba-box');
    if (id) send('box.tab', { id });
  }

  function activate(id: number) {
    if (!suppressClick) send('tab.activate', { id: String(id) });
  }

  function updateFades() {
    if (!list) return;
    fadeTop = list.scrollTop > 0;
    fadeBottom = list.scrollTop + list.clientHeight < list.scrollHeight - 1;
  }

  $effect(() => {
    void tabs.length;
    void drag?.index;
    queueMicrotask(updateFades);
  });
</script>

<div
  class="tabgroup"
  class:is-card-over={cardOver}
  role="presentation"
  ondragover={cardDragOver}
  ondragleave={() => (cardOver = false)}
  ondrop={cardDrop}
>
  <nav
    bind:this={list}
    class="tabs"
    class:fadey={fadeTop || fadeBottom}
    class:fade-top={fadeTop}
    class:fade-bottom={fadeBottom}
    aria-label="Tabs"
    onpointerdown={down}
    onscroll={updateFades}
  >
    {#each rows as row, i (row.kind === 'slot' ? 'slot' : row.tab.id)}
      {#if row.kind === 'slot'}
        <div class="tab-slot" aria-hidden="true" style:height="{drag?.height ?? 40}px"></div>
      {:else}
        <TabRow tab={row.tab} active={row.tab.id === active} onactivate={() => activate(row.tab.id)} onclose={() => send('tab.close', { id: String(row.tab.id) })} />
      {/if}
    {/each}
  </nav>
  <button class="tab-new" title="New tab (Ctrl+T)" onclick={() => send('tab.new')}>
    <Plus size={16} strokeWidth={1.7} />
    <span class="tab-new__t">New tab</span>
  </button>
</div>

{#if drag?.started && lifted}
  <div class="ghost" style:top="{drag.top}px" style:width="{drag.width}px" style:height="{drag.height}px" aria-hidden="true">
    <TabRow tab={lifted} active={false} onactivate={() => {}} onclose={() => {}} />
  </div>
{/if}

<style>
  .tabgroup { display: flex; flex-direction: column; gap: 2px; min-height: 0; flex: 0 1 auto; border-radius: var(--r-control); }
  .tabs {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-height: 84px; /* never squeezed below two rows */
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: none;
  }
  .tabs::-webkit-scrollbar { display: none; }
  .tabs.fadey {
    -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) var(--fade-a, 0px), var(--mask-ink) calc(100% - var(--fade-b, 0px)), transparent 100%);
    mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) var(--fade-a, 0px), var(--mask-ink) calc(100% - var(--fade-b, 0px)), transparent 100%);
  }
  .tabs.fade-top { --fade-a: 20px; }
  .tabs.fade-bottom { --fade-b: 24px; }
  .tabgroup.is-card-over { background: var(--drop-over); box-shadow: inset 0 0 0 1px var(--moss); }
  .tab-slot { flex-shrink: 0; border-radius: var(--r-control); background: var(--well); box-shadow: inset 0 0 0 1px var(--control-line); }
  .tab-new {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
    padding-inline: 12px 6px;
    border-radius: var(--r-control);
    color: var(--ink-2);
    text-align: start;
    flex-shrink: 0;
  }
  .tab-new__t { flex: 1; min-width: 0; }
  .tab-new:hover { background: var(--well); color: var(--ink); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); }
  .tab-new:active { transform: scale(0.985); transition: transform var(--t-press) var(--ease-out); }
  /* The lifted row follows the pointer: scale, green shadow, source dims (DESIGN.md Motion). */
  .ghost {
    position: fixed;
    left: var(--s-2);
    z-index: 5;
    pointer-events: none;
    transform: scale(1.04);
    box-shadow: var(--lift-shadow);
    border-radius: var(--r-control);
    background: var(--chip);
  }
  @media (prefers-reduced-motion: reduce) { .ghost { transform: none; } }
</style>
