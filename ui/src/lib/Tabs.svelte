<script lang="ts">
  import Plus from '@lucide/svelte/icons/plus';
  import TabRow from './TabRow.svelte';
  import { tick, onMount } from 'svelte';
  import { Lift } from './lift';
  import { on, send, WINDOWS } from './bridge';
  import X from '@lucide/svelte/icons/x';
  import { overSpace, leaveSpaces } from './spaceDrop';
  import type { SpaceInfo, TabInfo, TabGroup } from './messages';

  // The tab list under the address row (DESIGN.md "Tab row", motion: "reorder slot opens and
  // neighbours slide"). Rust owns the order; a drag shows its result at once and sends one
  // `tab.move` on release. Only transform and opacity animate; keyboard moves do not animate.
  // A row dragged onto the Favorites grid becomes a favorite (`fav.promote`); `grid` is the
  // grid's side of that (a slot opens under the pointer).
  type Grid = { tabStart(): void; tabEnd(): void; tabMove(x: number, y: number, listTop: number): boolean; tabDrop(): number | null };
  let { tabs, groups = [], spaces = [], active, grid }: { tabs: TabInfo[]; groups?: TabGroup[]; spaces?: SpaceInfo[]; active: number | null; grid?: Grid } = $props();

  // Split view: a split is ONE tab in the list (DESIGN.md "Split view"), its pages side by side
  // in one row. `combo` gives, for the first row of a split, its tabs as drawn (in list order),
  // and for its other rows `skip` (they are drawn in the first's row).
  function combo(id: number, i: number): { tabs: TabInfo[] } | 'skip' | null {
    const group = groups.find((g) => g.tabs.includes(id));
    if (!group) return null;
    const inGroup = (r: Row | undefined) => r?.kind === 'tab' && group.tabs.includes(r.tab.id);
    if (inGroup(rows[i - 1])) return 'skip';
    const out: TabInfo[] = [];
    for (let k = i; inGroup(rows[k]); k++) out.push((rows[k] as { kind: 'tab'; tab: TabInfo }).tab);
    return out.length > 1 ? { tabs: out } : null;
  }

  // A tab's name is typed in its row: double-click, or Rename tab in its menu. An empty name
  // gives it its page's title again.
  let editing = $state<number | null>(null);
  function rename(id: number) {
    if (tabs.find((t) => t.id === id)?.url !== 'rimba://settings') editing = id;
  }
  function named(id: number, name: string | null) {
    editing = null;
    if (name !== null) send('tab.rename', { id: String(id), name });
  }
  function dbl(e: MouseEvent) {
    const t = e.target as HTMLElement;
    const id = t.closest<HTMLElement>('[data-tab]')?.dataset.tab;
    if (id && !t.closest('.tab__x, .tab__snd, input')) rename(+id);
  }

  function closeAll(ids: number[]) {
    for (const id of ids) send('tab.close', { id: String(id) });
  }

  type Drag = {
    id: number;
    pointer: number;
    x0: number;
    y0: number;
    started: boolean;
    space: number | null; // over another space's name: it goes there
    onGrid: boolean; // over the Favorites grid: the list keeps its slot where it was
    index: number; // where the slot is, among the other rows
    height: number;
    width: number;
    top: number; // ghost position
    grab: number; // pointer offset inside the row
    out: boolean; // carried out of the sidebar window: the flyer carries it, the order snaps back
    from: number; // where the row was, among all rows
    cx: number; // the row's centre on screen when it was picked up
    cy: number;
  };

  let list: HTMLElement | undefined = $state();
  let drag = $state<Drag | null>(null);
  let fadeTop = $state(false);
  let fadeBottom = $state(false);
  let cardOver = $state(false); // a card dragged from the Box is over the list
  let target = $state({ on: false, over: false }); // a Box card is being carried to this list
  let tileAt = $state<number | null>(null); // a favorite's tile is over the list: where its slot is
  let menu = $state<{ id: number; x: number; y: number } | null>(null);
  let ghostEl: HTMLElement | undefined = $state();
  let group: HTMLElement | undefined = $state();
  let lift: Lift | undefined;

  type Row = { kind: 'tab'; tab: TabInfo } | { kind: 'slot' };

  // The rows as drawn: during a drag the lifted one leaves and a slot opens at `index`.
  const rows: Row[] = $derived.by(() => {
    if (!drag?.started) {
      const all = tabs.map((tab): Row => ({ kind: 'tab', tab }));
      if (tileAt !== null) all.splice(tileAt, 0, { kind: 'slot' });
      return all;
    }
    const others = tabs.filter((t) => t.id !== drag!.id).map((tab): Row => ({ kind: 'tab', tab }));
    others.splice(drag.index, 0, { kind: 'slot' });
    return others;
  });
  // Rows as they take room: a split's pages share one row.
  const drawn = $derived(rows.filter((r, i) => r.kind === 'slot' || combo(r.tab.id, i) !== 'skip').length);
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
    if (e.button !== 0 || (e.target as HTMLElement).closest('.tab__x, .tab__snd, input')) return;
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-tab]');
    if (!el) return;
    const r = el.getBoundingClientRect();
    const from = tabs.findIndex((t) => t.id === +el.dataset.tab!);
    drag = { id: +el.dataset.tab!, pointer: e.pointerId, x0: e.clientX, y0: e.clientY, started: false, space: null, onGrid: false, index: from, height: r.height, width: r.width, top: r.top, grab: e.clientY - r.top, out: false, from, cx: e.screenX - e.clientX + r.left + r.width / 2, cy: e.screenY - e.clientY + r.top + r.height / 2 };
    menu = null;
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up, { once: true });
    window.addEventListener('keydown', esc, true);
    window.addEventListener('pointercancel', cancel, { once: true });
  }

  const outside = (e: PointerEvent) => e.clientX < 0 || e.clientY < 0 || e.clientX > window.innerWidth || e.clientY > window.innerHeight;

  /** The gap among `others` the pointer is in: before the first row whose middle is below it. */
  function gapAt(y: number, others: HTMLElement[]): number {
    const i = others.findIndex((el) => {
      const b = el.getBoundingClientRect();
      return y < b.top + b.height / 2;
    });
    return i < 0 ? others.length : i;
  }

  // ---- a favorite's tile dragged over the list (called by Favorites.svelte)
  /** The pointer is at x, y while dragging a tile: open a slot when it is over the list or the
   *  New tab row under it. */
  export function tileMove(x: number, y: number): boolean {
    const r = group?.getBoundingClientRect();
    const over = !!r && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    const at = over ? gapAt(y, Array.from(list?.querySelectorAll<HTMLElement>('[data-tab]') ?? [])) : null;
    if (at !== tileAt) {
      const before = rects();
      tileAt = at;
      tick().then(() => flip(before));
    }
    return over;
  }

  /** Where the dragged tile lands in the list, or null when it is not over it. */
  export function tileDrop(): number | null {
    return tileAt;
  }

  export function tileEnd() {
    tileAt = null;
  }

  async function move(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.pointer) return;
    if (!drag.started) {
      if (Math.hypot(e.clientX - drag.x0, e.clientY - drag.y0) < 5) return;
      drag.started = true;
      send('drag.hold', { on: '1' });
      grid?.tabStart();
      await tick();
      if (ghostEl && drag) {
        const r = list?.querySelector<HTMLElement>('.tab-slot')?.getBoundingClientRect();
        lift?.remove();
        lift = new Lift(ghostEl, (r?.left ?? 8) + drag.width / 2, (r?.top ?? drag.top) + drag.height / 2, drag.width, drag.height);
      }
    }
    if (!drag) return;
    // The ghost sits below-right of the pointer so the slot stays visible (the concept: +14, +12).
    lift?.moveTo(e.clientX + 14 + drag.width / 2, e.clientY + 12 + drag.height / 2);
    // What the person sees carried is the flyer, a window above everything, from the first move:
    // the row never shows cut off at the sidebar's edge (the ghost in this page stays hidden).
    if (!outside(e)) send('drag.chip', { id: String(drag.id), x: String(e.screenX), y: String(e.screenY) });
    // Carried out over the page: the flyer window carries it, the Save zone appears, and the
    // order goes back and stays put. The pointer is still ours while the button is down.
    const out = outside(e);
    drag.space = out ? null : overSpace(e.clientX, e.clientY);
    if (out) {
      leaveSpaces();
      send('drag.out', { kind: 'tab', id: String(drag.id), x: String(e.screenX), y: String(e.screenY), sx: String(drag.cx), sy: String(drag.cy) });
      if (!drag.out) {
        const before = rects();
        drag.out = true;
        drag.onGrid = false;
        grid?.tabMove(-1, -1, 0);
        drag.index = drag.from;
        await Promise.resolve();
        requestAnimationFrame(() => flip(before));
      }
      return;
    }
    if (drag.out) {
      drag.out = false;
      send('drag.in');
    }
    drag.top = e.clientY - drag.grab;
    if (drag.space !== null) {
      drag.onGrid = false;
      grid?.tabMove(-1, -1, 0);
      return;
    }
    drag.onGrid = grid?.tabMove(e.clientX, e.clientY, list?.getBoundingClientRect().top ?? 0) ?? false;
    if (drag.onGrid) return;
    // Which gap is the pointer in? Compare with the midpoints of the rows still in the list.
    const others = Array.from(list?.querySelectorAll<HTMLElement>('[data-tab]') ?? []).filter((el) => +el.dataset.tab! !== drag!.id);
    const slot = list?.querySelector<HTMLElement>('.tab-slot');
    let idx = gapAt(e.clientY, others);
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
    window.removeEventListener('keydown', esc, true);
    if (drag?.started) {
      send('drag.hold', { on: '0' });
      // Dropped in the list (or put back): the flyer goes; one carried out ends with `drag.end`.
      if (!drag.out) send('drag.chip', { id: String(drag.id), x: '0', y: '0', end: '1' });
    }
    grid?.tabEnd();
    leaveSpaces();
  }

  // The lifted row lands in its slot, then the row settles (the concept's "land, then pulse").
  function settle(id: number, done: () => void) {
    const slot = list?.querySelector<HTMLElement>('.tab-slot');
    const l = lift;
    lift = undefined;
    const end = () => {
      done();
      l?.remove();
      tick().then(() => {
        const row = list?.querySelector<HTMLElement>(`[data-tab="${id}"]`);
        if (row && !matchMedia('(prefers-reduced-motion: reduce)').matches) row.animate([{ transform: 'scale(1.02)' }, { transform: 'none' }], { duration: 200, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' });
      });
    };
    if (l && slot) l.land(slot.getBoundingClientRect(), { scale: 1 }, end);
    else end();
  }

  let suppressClick = false;
  function up(e: PointerEvent) {
    const at = grid?.tabDrop() ?? null;
    finish();
    const d = drag;
    if (!d?.started) {
      drag = null;
      return;
    }
    suppressClick = true;
    setTimeout(() => (suppressClick = false), 0);
    if (d.out) {
      // Over the Save zone the page is saved and thrown into the Shelf; elsewhere the flyer flies back.
      send('drag.end', { x: String(e.screenX), y: String(e.screenY), cancel: '0' });
      lift?.remove();
      lift = undefined;
      drag = null;
      return;
    }
    if (d.space !== null) {
      lift?.remove();
      lift = undefined;
      drag = null;
      send('tab.space', { id: String(d.id), to: String(d.space) });
      return;
    }
    if (d.onGrid && at !== null) {
      lift?.remove();
      lift = undefined;
      drag = null;
      send('fav.promote', { tab: String(d.id), at: String(at) });
      return;
    }
    if (d.from !== d.index) send('tab.move', { id: String(d.id), to: String(d.index) });
    settle(d.id, () => (drag = null));
  }

  function cancel() {
    finish();
    const d = drag;
    if (d?.out) send('drag.end', { x: '0', y: '0', cancel: '1' });
    if (!d?.started) {
      drag = null;
      return;
    }
    // Back where it came from.
    d.index = d.from;
    d.out = false;
    d.space = null;
    settle(d.id, () => (drag = null));
  }

  // Esc puts the row back.
  function esc(e: KeyboardEvent) {
    if (e.key === 'Escape' && drag?.started) {
      e.preventDefault();
      e.stopPropagation();
      cancel();
    }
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

  // Rust needs the tab list's place to know when a card from the Box is over it.
  let lastRect = '';
  function reportRect() {
    if (!group) return;
    const r = group.getBoundingClientRect();
    const v = [r.x, r.y, r.width, r.height].map(Math.round).join(',');
    if (v === lastRect) return;
    lastRect = v;
    send('tabs.rect', { x: String(Math.round(r.x)), y: String(Math.round(r.y)), w: String(Math.round(r.width)), h: String(Math.round(r.height)) });
  }

  onMount(() => {
    const ro = new ResizeObserver(reportRect);
    if (group) ro.observe(group);
    ro.observe(document.documentElement);
    const off = on('tabs.target', (d) => (target = d));
    // Esc goes to the page's window, not to this one: Rust relays it while a drag is on.
    const offCancel = on('drag.cancel', () => drag?.started && cancel());
    const close = () => (menu = null);
    window.addEventListener('blur', close);
    return () => {
      off();
      offCancel();
      ro.disconnect();
      window.removeEventListener('blur', close);
    };
  });

  function context(e: MouseEvent) {
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-tab]');
    if (!el) return;
    e.preventDefault();
    const x = Math.min(e.clientX, window.innerWidth - 176);
    // Rename, Favorites, Mute, New window, Close, perhaps Unsplit, and the other spaces.
    const y = Math.max(8, Math.min(e.clientY, window.innerHeight - 16 - 36 * (5 + spaces.length)));
    menu = { id: +el.dataset.tab!, x, y };
  }

  function menuDo(what: 'rename' | 'fav' | 'close' | 'unsplit' | 'window' | 'mute') {
    const m = menu;
    menu = null;
    if (!m) return;
    if (what === 'rename') rename(m.id);
    else if (what === 'fav') send('fav.promote', { tab: String(m.id), at: '9999' });
    else if (what === 'unsplit') send('tab.unsplit', { id: String(m.id) });
    else if (what === 'window') send('tab.window', { id: String(m.id) });
    else if (what === 'mute') send('tab.mute', { id: String(m.id), on: tabs.find((t) => t.id === m.id)?.muted ? '0' : '1' });
    else send('tab.close', { id: String(m.id) });
  }

  function toSpace(to: number) {
    const m = menu;
    menu = null;
    if (m) send('tab.space', { id: String(m.id), to: String(to) });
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
    void tileAt;
    queueMicrotask(updateFades);
  });
</script>

<div
  bind:this={group}
  class="tabgroup"
  class:is-target={target.on}
  class:is-over={target.over}
  class:is-card-over={cardOver}
  role="presentation"
  ondragover={cardDragOver}
  ondragleave={() => (cardOver = false)}
  ondrop={cardDrop}
>
  <nav
    bind:this={list}
    class="tabs"
    class:is-many={drawn >= 2}
    class:fadey={fadeTop || fadeBottom}
    class:fade-top={fadeTop}
    class:fade-bottom={fadeBottom}
    aria-label="Tabs"
    onpointerdown={down}
    oncontextmenu={context}
    ondblclick={dbl}
    onscroll={updateFades}
  >
    {#each rows as row, i (row.kind === 'slot' ? 'slot' : row.tab.id)}
      {#if row.kind === 'slot'}
        <div class="tab-slot" aria-hidden="true" style:height="{drag?.height ?? 40}px"></div>
      {:else}
        {@const c = combo(row.tab.id, i)}
        {#if c === 'skip'}
          <!-- drawn in its split's row -->
        {:else if c}
          {@const shown = c.tabs.some((t) => t.id === active)}
          <div class="combo" class:is-shown={shown} role="group" aria-label="Split view: {c.tabs.length} tabs">
            {#each c.tabs as t, k (t.id)}
              {#if k > 0}<span class="combo__sep" aria-hidden="true"></span>{/if}
              <TabRow tab={t} active={t.id === active} part editing={editing === t.id} onname={(n) => named(t.id, n)} onactivate={() => activate(t.id)} onclose={() => send('tab.close', { id: String(t.id) })} />
            {/each}
            <button class="combo__x" data-anim="close" aria-label="Close split" title="Close these {c.tabs.length} tabs" onclick={() => closeAll(c.tabs.map((t) => t.id))}>
              <X size={12} strokeWidth={1.8} />
            </button>
          </div>
        {:else}
          <TabRow tab={row.tab} active={row.tab.id === active} editing={editing === row.tab.id} onname={(n) => named(row.tab.id, n)} onactivate={() => activate(row.tab.id)} onclose={() => send('tab.close', { id: String(row.tab.id) })} />
        {/if}
      {/if}
    {/each}
  </nav>
  <button class="tab-new" data-anim="plus" title="New tab (Ctrl+T)" onclick={() => send('tab.new')}>
    <Plus size={16} strokeWidth={1.7} />
    <span class="tab-new__t">{target.on ? 'Open as tab' : 'New tab'}</span>
  </button>
</div>

{#if drag?.started && lifted}
  <div bind:this={ghostEl} class="ghost" class:is-out={drag.out} aria-hidden="true">
    <TabRow tab={lifted} active={false} onactivate={() => {}} onclose={() => {}} />
  </div>
{/if}

{#if menu}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="menu-scrim" onpointerdown={() => (menu = null)} oncontextmenu={(e) => { e.preventDefault(); menu = null; }} onkeydown={(e) => e.key === 'Escape' && (menu = null)}></div>
  <div class="menu" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
    <button role="menuitem" onclick={() => menuDo('rename')}>Rename tab</button>
    <button role="menuitem" onclick={() => menuDo('fav')}>Add to Favorites</button>
    <button role="menuitem" onclick={() => menuDo('mute')}>{tabs.find((t) => t.id === menu!.id)?.muted ? 'Unmute tab' : 'Mute tab'}</button>
    {#if !WINDOWS}<button role="menuitem" onclick={() => menuDo('window')}>Move to new window</button>{/if}
    {#each spaces.filter((s) => s.id !== tabs[0]?.space) as s (s.id)}
      <button role="menuitem" onclick={() => toSpace(s.id)}>Move to {s.name}</button>
    {/each}
    {#if groups.some((g) => g.tabs.includes(menu!.id))}
      <button role="menuitem" onclick={() => menuDo('unsplit')}>Unsplit</button>
    {/if}
    <button role="menuitem" onclick={() => menuDo('close')}>Close tab</button>
  </div>
{/if}

<style>
  .tabgroup { display: flex; flex-direction: column; gap: 2px; min-height: 0; flex: 0 1 auto; border-radius: var(--r-control); }
  .tabs {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-height: 0; /* an empty list or one row takes no more than its rows */
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: none;
  }
  .tabs.is-many { min-height: 84px; } /* never squeezed below two rows */
  .tabs::-webkit-scrollbar { display: none; }
  .tabs.fadey {
    -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) var(--fade-a, 0px), var(--mask-ink) calc(100% - var(--fade-b, 0px)), transparent 100%);
    mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) var(--fade-a, 0px), var(--mask-ink) calc(100% - var(--fade-b, 0px)), transparent 100%);
  }
  .tabs.fade-top { --fade-a: 20px; }
  .tabs.fade-bottom { --fade-b: 24px; }
  .tabgroup.is-target { box-shadow: inset 0 0 0 2px var(--ink-3); background: var(--well); }
  .tabgroup.is-over, .tabgroup.is-card-over { box-shadow: inset 0 0 0 2px var(--ink); background: var(--drop-over); }
  /* A split: one 40 px tab row, its pages side by side, a hairline between, one close at the
     end. Shown (one of its pages active): the active tab's --chip and small shadow on the whole
     row, the active page's part ringed in moss. */
  .combo {
    position: relative;
    display: flex;
    align-items: center;
    min-height: 40px;
    padding-inline: 0 6px;
    border-radius: var(--r-control);
    flex-shrink: 0;
    color: var(--ink-2);
  }
  .combo:hover { background: var(--well); }
  .combo.is-shown { background: var(--chip); color: var(--ink); box-shadow: var(--sh-small); }
  .combo > :global(.tab) { flex: 1 1 0; min-width: 0; }
  .combo.is-shown > :global(.tab.is-active) { box-shadow: inset 0 0 0 1px var(--moss); background: transparent; }
  .combo__sep { flex: 0 0 1px; align-self: stretch; margin-block: 10px; background: var(--control-line); }
  .combo__x {
    width: 28px;
    height: 28px;
    flex: 0 0 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--ink-3);
    opacity: 0;
    transition: opacity var(--t-hover) var(--ease-out), background var(--t-hover) var(--ease-out);
  }
  .combo:hover .combo__x, .combo.is-shown .combo__x, .combo__x:focus-visible { opacity: 1; }
  .combo__x:hover { background: var(--well); color: var(--ink); }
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
  /* The lifted row's place in the list (lift.ts moves it for the slot and the landing). It is never
     seen: the flyer window carries the row from the first move, over the sidebar's edge and the
     page alike. */
  .ghost {
    position: fixed;
    z-index: 5;
    pointer-events: none;
    box-shadow: var(--lift-shadow);
    border-radius: var(--r-control);
    background: var(--chip);
    will-change: transform;
  }
  .ghost, .ghost.is-out { visibility: hidden; }
  .menu-scrim { position: fixed; inset: 0; z-index: 8; }
  .menu {
    position: fixed;
    z-index: 9;
    min-width: 168px;
    padding: var(--s-1);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    display: flex;
    flex-direction: column;
  }
  .menu button { min-height: 36px; max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-inline: var(--s-3); border-radius: var(--r-thumb); text-align: start; color: var(--ink); }
  .menu button:hover { background: var(--well); }
</style>
