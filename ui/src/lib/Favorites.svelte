<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Volume2 from '@lucide/svelte/icons/volume-2';
  import VolumeX from '@lucide/svelte/icons/volume-x';
  import { send } from './bridge';
  import { overSpace, leaveSpaces } from './spaceDrop';
  import type { FavInfo, SpaceInfo } from './messages';
  import Globe from '@lucide/svelte/icons/globe';
  import { glyphColor, hostOf } from './glyph';

  // The favorites grid under the address row (DESIGN.md "Favorites grid"): square tiles in
  // `repeat(auto-fill, minmax(48px, 1fr))`, at most two rows and then a `+N` tile. A favorite is
  // its own tab, so a tile opens its page and there is no tab row. Rust owns the list; a drag
  // shows its result at once and sends one `fav.move` on release. A tab dragged from the tab
  // list opens a slot here (see `Tabs.svelte`, through `tabMove`/`tabDrop`), and a tile dragged
  // onto that list goes back to the tabs (`fav.demote`); `list` is the list's side of that.
  // With no favorites the grid is one row of faint slots that says a tab can be dropped there.
  type List = { tileMove(x: number, y: number): boolean; tileDrop(): number | null; tileEnd(): void };
  let { favs, spaces = [], list }: { favs: FavInfo[]; spaces?: SpaceInfo[]; list?: List } = $props();

  type Lift = {
    id: number;
    pointer: number;
    x0: number;
    y0: number;
    started: boolean;
    idx: number; // where the slot is, among the other tiles
    w: number;
    h: number;
    gx: number; // ghost position
    gy: number;
    ox: number; // pointer offset inside the tile
    oy: number;
    space: number | null; // over another space's name: it goes there
  };
  type Cell = { k: 'fav'; f: FavInfo } | { k: 'slot'; fresh: boolean } | { k: 'more'; n: number; open: boolean };

  let grid: HTMLElement | undefined = $state();
  let cols = $state(4);
  let expanded = $state(false);
  let focus = $state(0);
  let lift = $state<Lift | null>(null);
  let tabDrag = $state(false); // a tab row is being dragged
  let tabOver = $state<number | null>(null); // where its slot is, while it is over the grid
  let optimistic = $state<number[] | null>(null); // the order just dropped, until Rust confirms

  const ordered = $derived.by(() => {
    if (!optimistic) return favs;
    const byId = new Map(favs.map((f) => [f.id, f]));
    const out = optimistic.map((id) => byId.get(id)).filter((f): f is FavInfo => !!f);
    return out.length === favs.length ? out : favs;
  });
  // A new list from Rust replaces the dropped order.
  $effect(() => {
    void favs;
    optimistic = null;
  });

  const dragging = $derived(!!lift?.started || tabDrag);

  // The tiles as drawn: during a drag the lifted tile leaves and a slot opens where it will land.
  const cells: Cell[] = $derived.by(() => {
    let out: Cell[] = ordered.filter((f) => !(lift?.started && f.id === lift.id)).map((f): Cell => ({ k: 'fav', f }));
    if (lift?.started) out.splice(lift.idx, 0, { k: 'slot', fresh: false });
    else if (tabOver !== null) out.splice(Math.min(tabOver, out.length), 0, { k: 'slot', fresh: true });
    const cap = cols * 2;
    // Every tile shows while a tile is moved, and while a tab row is held over the grid; a tab
    // dragged elsewhere in the sidebar leaves the grid as it was (it opens when the tab reaches it).
    const all = !!lift?.started || (tabDrag && tabOver !== null);
    if (!all && out.length > cap) {
      if (!expanded) {
        const shown = cap - 1;
        out = [...out.slice(0, shown), { k: 'more', n: out.length - shown, open: false }];
      } else {
        out.push({ k: 'more', n: 0, open: true });
      }
    }
    return out;
  });

  const stateOf = (f: FavInfo) => (f.active ? ', showing' : f.loaded ? ', loaded' : '') + (f.muted ? ', muted' : f.audible ? ', playing sound' : '');

  // Columns the grid has now, to know where two rows end.
  $effect(() => {
    if (!grid) return;
    const measure = () => {
      // The sidebar slid away is a few pixels wide: one column then would fold the favorites into
      // "+N", still there for a moment when it slides back in.
      if (grid!.clientWidth < 100) return;
      const c = getComputedStyle(grid!).gridTemplateColumns;
      if (c && c !== 'none') cols = c.split(' ').length;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(grid);
    return () => ro.disconnect();
  });

  function rects(): Map<string, DOMRect> {
    const m = new Map<string, DOMRect>();
    grid?.querySelectorAll<HTMLElement>('[data-fav], .fav--slot').forEach((el) => m.set(el.dataset.fav ?? 'slot', el.getBoundingClientRect()));
    return m;
  }

  // FLIP: neighbours slide from where they were to where they are now.
  function flip(before: Map<string, DOMRect>) {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    grid?.querySelectorAll<HTMLElement>('[data-fav]').forEach((el) => {
      const b = before.get(el.dataset.fav!);
      if (!b) return;
      const a = el.getBoundingClientRect();
      const dx = b.left - a.left;
      const dy = b.top - a.top;
      if (!dx && !dy) return;
      el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], { duration: 200, easing: 'cubic-bezier(0.77, 0, 0.175, 1)' });
    });
  }

  // The slot index for a pointer position: after the tile whose centre is nearest on its right side.
  function indexAt(x: number, y: number): number {
    const tiles = Array.from(grid?.querySelectorAll<HTMLElement>('[data-fav]') ?? []);
    let best = tiles.length;
    let bd = Infinity;
    tiles.forEach((t, k) => {
      const r = t.getBoundingClientRect();
      const cx = r.left + r.width / 2;
      const cy = r.top + r.height / 2;
      const d = Math.hypot(x - cx, (y - cy) * 1.4);
      if (d < bd) {
        bd = d;
        best = x < cx ? k : k + 1;
      }
    });
    return best;
  }

  async function slotTo(set: () => void) {
    const before = rects();
    set();
    await Promise.resolve();
    requestAnimationFrame(() => flip(before));
  }

  // ---- reorder by drag
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    const t = e.target as HTMLElement;
    if (t.closest('.fav__x, .fav__snd, .fav--more')) return;
    const el = t.closest<HTMLElement>('[data-fav]');
    if (!el) return;
    const r = el.getBoundingClientRect();
    const id = +el.dataset.fav!;
    lift = { id, pointer: e.pointerId, x0: e.clientX, y0: e.clientY, started: false, idx: ordered.findIndex((f) => f.id === id), w: r.width, h: r.height, gx: r.left, gy: r.top, ox: e.clientX - r.left, oy: e.clientY - r.top, space: null };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up, { once: true });
    window.addEventListener('pointercancel', cancel, { once: true });
  }

  function move(e: PointerEvent) {
    if (!lift || e.pointerId !== lift.pointer) return;
    if (!lift.started) {
      if (Math.hypot(e.clientX - lift.x0, e.clientY - lift.y0) < 5) return;
      lift.started = true;
    }
    lift.gx = e.clientX - lift.ox;
    lift.gy = e.clientY - lift.oy;
    lift.space = overSpace(e.clientX, e.clientY);
    // Over the tab list a slot opens there, and the one in the grid stays where it was.
    if (list?.tileMove(lift.space === null ? e.clientX : -1, e.clientY)) return;
    if (lift.space !== null) return;
    const idx = indexAt(e.clientX, e.clientY);
    if (idx !== lift.idx) slotTo(() => (lift!.idx = idx));
  }

  function finish() {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointercancel', cancel);
    list?.tileEnd();
    leaveSpaces();
  }

  let suppressClick = false;
  function up() {
    const at = list?.tileDrop() ?? null;
    finish();
    const d = lift;
    lift = null;
    if (!d?.started) return;
    suppressClick = true;
    setTimeout(() => (suppressClick = false), 0);
    if (d.space !== null) {
      send('fav.space', { id: String(d.id), to: String(d.space) });
      return;
    }
    if (at !== null) {
      send('fav.demote', { id: String(d.id), at: String(at) });
      return;
    }
    const from = ordered.findIndex((f) => f.id === d.id);
    if (from === d.idx) return;
    const ids = ordered.map((f) => f.id).filter((id) => id !== d.id);
    ids.splice(d.idx, 0, d.id);
    optimistic = ids;
    setTimeout(() => (optimistic = null), 800); // Rust did not answer: show its order
    send('fav.move', { id: String(d.id), to: String(d.idx) });
  }

  function cancel() {
    finish();
    lift = null;
  }

  // ---- a tab row dragged over the grid (called by Tabs.svelte)
  export function tabStart() {
    tabDrag = true;
    tabOver = null;
  }

  export function tabEnd() {
    tabDrag = false;
    tabOver = null;
  }

  /**
   * The pointer is at x, y while dragging a tab row: open a slot when it is over the grid (with
   * no favorites, its first empty slot). Only the pointer inside the grid drops: overshooting the
   * top of the list while reordering never promotes a tab.
   */
  export function tabMove(x: number, y: number, _listTop: number): boolean {
    if (!grid) return false;
    const r = grid.getBoundingClientRect();
    const over = x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    if (!over) {
      if (tabOver !== null) slotTo(() => (tabOver = null));
      return false;
    }
    const idx = indexAt(x, y);
    if (idx !== tabOver) slotTo(() => (tabOver = idx));
    return true;
  }

  /** Where the dragged tab lands in the grid, or null when it is not over it. */
  export function tabDrop(): number | null {
    return tabOver;
  }

  // ---- open, remove, keyboard
  function open(f: FavInfo) {
    if (!suppressClick) send('fav.open', { id: String(f.id) });
  }

  function mute(f: FavInfo) {
    send('fav.mute', { id: String(f.id), on: f.muted ? '0' : '1' });
  }

  function remove(f: FavInfo) {
    send('fav.remove', { id: String(f.id) });
  }

  // ---- right-click menu
  let menu = $state<{ f: FavInfo; x: number; y: number } | null>(null);
  function context(e: MouseEvent) {
    const id = (e.target as HTMLElement).closest<HTMLElement>('[data-fav]')?.dataset.fav;
    const f = favs.find((x) => String(x.id) === id);
    if (!f) return;
    e.preventDefault();
    menu = { f, x: Math.min(e.clientX, window.innerWidth - 216), y: Math.max(8, Math.min(e.clientY, window.innerHeight - 24 - 36 * (3 + spaces.length))) };
  }
  function menuDo(what: 'home' | 'mute' | 'tabs' | 'remove') {
    const m = menu;
    menu = null;
    if (!m) return;
    if (what === 'home') send('fav.sethome', { id: String(m.f.id) });
    else if (what === 'mute') mute(favs.find((f) => f.id === m.f.id) ?? m.f);
    else if (what === 'tabs') send('fav.demote', { id: String(m.f.id), at: '9999' });
    else remove(m.f);
  }

  function toSpace(to: number) {
    const m = menu;
    menu = null;
    if (m) send('fav.space', { id: String(m.f.id), to: String(to) });
  }

  function buttons(): HTMLElement[] {
    return Array.from(grid?.querySelectorAll<HTMLElement>('.fav__b') ?? []);
  }

  function key(e: KeyboardEvent) {
    const btn = (e.target as HTMLElement).closest<HTMLElement>('.fav__b');
    if (!btn) return;
    const all = buttons();
    const i = all.indexOf(btn);
    let j: number | null = null;
    if (e.key === 'ArrowRight') j = i + 1;
    else if (e.key === 'ArrowLeft') j = i - 1;
    else if (e.key === 'ArrowDown') j = i + cols;
    else if (e.key === 'ArrowUp') j = i - cols;
    else if (e.key === 'Home') j = 0;
    else if (e.key === 'End') j = all.length - 1;
    if (j !== null) {
      e.preventDefault();
      const to = all[Math.max(0, Math.min(all.length - 1, j))];
      to.focus();
      if (to.dataset.i) focus = +to.dataset.i;
      return;
    }
    const id = btn.closest<HTMLElement>('[data-fav]')?.dataset.fav;
    if ((e.key === 'Delete' || e.key === 'Backspace') && id) {
      e.preventDefault();
      send('fav.remove', { id });
    }
  }
</script>

{#if favs.length}
  <!-- The list only forwards its tiles' pointer and key events (drag, arrows, Delete); the tiles are the buttons. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div bind:this={grid} class="favs" class:is-dragging={dragging} role="list" aria-label="Favorites" onpointerdown={down} onkeydown={key} oncontextmenu={context}>
    {#each cells as c (c.k === 'fav' ? c.f.id : c.k)}
      {#if c.k === 'slot'}
        <div class="fav fav--slot" class:is-over={c.fresh && tabOver !== null} aria-hidden="true"></div>
      {:else if c.k === 'more'}
        <div class="fav fav--more" role="listitem">
          <button
            class="fav__b fav__more"
            aria-expanded={c.open}
            aria-label={c.open ? 'Show fewer favorites' : `Show ${c.n} more favorites`}
            onclick={() => (expanded = !expanded)}
          >
            {#if c.open}<ChevronUp size={16} strokeWidth={1.8} />{:else}+{c.n}{/if}
          </button>
        </div>
      {:else}
        {@const f = c.f}
        {@const i = ordered.indexOf(f)}
        <div class="fav" class:is-active={f.active} class:is-closed={!f.loaded && !f.active} role="listitem" data-fav={f.id}>
          <button
            class="fav__b"
            data-i={i}
            tabindex={i === Math.min(focus, ordered.length - 1) ? 0 : -1}
            aria-current={f.active ? 'page' : undefined}
            aria-keyshortcuts="Delete"
            title={`${f.title || hostOf(f.url)}\n${hostOf(f.url)}`}
            aria-label={`${f.title || hostOf(f.url)}, ${hostOf(f.url)}${stateOf(f)}`}
            onclick={() => open(f)}
            onfocus={() => (focus = i)}
          >
            {#if f.favicon}
              <img class="fav__img" src={f.favicon} alt="" width="22" height="22" draggable="false" />
            {:else}
              <span class="fav__mark" style:--c={glyphColor(f.url)} aria-hidden="true"><Globe size={20} strokeWidth={1.8} /></span>
            {/if}
            {#if f.loaded && !f.active}<span class="fav__dot" aria-hidden="true"></span>{/if}
          </button>
          <button class="fav__x" tabindex="-1" aria-label={`Remove ${f.title || hostOf(f.url)} from Favorites`} onclick={() => remove(f)}>
            <X size={10} strokeWidth={2} />
          </button>
          {#if f.muted || f.audible}
            {@const say = f.muted ? 'Unmute' : 'Mute'}
            <button class="fav__snd" class:is-muted={f.muted} tabindex="-1" title={say} aria-label={`${say} ${f.title || hostOf(f.url)}`} onclick={() => mute(f)}>
              {#if f.muted}<VolumeX size={11} strokeWidth={2} />{:else}<Volume2 size={11} strokeWidth={2} />{/if}
            </button>
          {/if}
        </div>
      {/if}
    {/each}
  </div>
{:else}
  <div bind:this={grid} class="favs is-empty" class:is-ready={tabDrag} role="group" aria-label="Favorites, none yet">
    {#each { length: cols } as _, i (i)}
      <div class="fav fav--slot" class:is-over={i === 0 && tabOver !== null} aria-hidden="true"></div>
    {/each}
    <span class="favs__hint">Drop a tab here</span>
  </div>
{/if}

{#if menu}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="menu-scrim" onpointerdown={() => (menu = null)} oncontextmenu={(e) => { e.preventDefault(); menu = null; }} onkeydown={(e) => e.key === 'Escape' && (menu = null)}></div>
  <div class="menu" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
    <button role="menuitem" disabled={!menu.f.loaded} title={menu.f.loaded ? 'Open this favorite at the page it shows now' : 'Open the favorite first'} onclick={() => menuDo('home')}>Set current page as home</button>
    {#if menu.f.loaded}<button role="menuitem" onclick={() => menuDo('mute')}>{favs.find((f) => f.id === menu!.f.id)?.muted ? 'Unmute' : 'Mute'}</button>{/if}
    <button role="menuitem" onclick={() => menuDo('tabs')}>Move to tabs</button>
    {#each spaces.filter((s) => s.id !== menu!.f.space) as s (s.id)}
      <button role="menuitem" onclick={() => toSpace(s.id)}>Move to {s.name}</button>
    {/each}
    <button role="menuitem" onclick={() => menuDo('remove')}>Remove from Favorites</button>
  </div>
{/if}

{#if lift?.started}
  {@const f = favs.find((x) => x.id === lift!.id)}
  {#if f}
    <div class="ghost" style:left="{lift.gx}px" style:top="{lift.gy}px" style:width="{lift.w}px" style:height="{lift.h}px" aria-hidden="true">
      {#if f.favicon}
        <img class="fav__img" src={f.favicon} alt="" width="22" height="22" />
      {:else}
        <span class="fav__mark" style:--c={glyphColor(f.url)}><Globe size={20} strokeWidth={1.8} /></span>
      {/if}
    </div>
  {/if}
{/if}

<style>
  .menu-scrim { position: fixed; inset: 0; z-index: 8; }
  .menu {
    position: fixed;
    z-index: 9;
    min-width: 200px;
    padding: var(--s-1);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    display: flex;
    flex-direction: column;
  }
  .menu button { min-height: 36px; padding-inline: var(--s-3); border-radius: var(--r-thumb); text-align: start; color: var(--ink); }
  .menu button:hover:not(:disabled) { background: var(--well); }
  .menu button:disabled { color: var(--ink-3); }
  .favs {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(48px, 1fr));
    gap: var(--s-2);
    flex-shrink: 0; /* never scrolls: two rows, then a +N tile */
  }
  .fav { position: relative; aspect-ratio: 1; min-height: 44px; }
  .fav__b {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    border-radius: var(--r-control);
    background: var(--well);
    box-shadow: inset 0 1px 0 var(--glass-edge);
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
  }
  .fav__b:active { transform: scale(0.96); transition: transform var(--t-press) var(--ease-out); }
  .fav__b:hover { background: var(--well-2); transition: background-color var(--t-hover) var(--ease-out); }
  .fav.is-active .fav__b { background: var(--moss-tint); box-shadow: inset 0 0 0 1.5px var(--moss); }
  .fav__img { width: 22px; height: 22px; border-radius: 5px; object-fit: contain; pointer-events: none; }
  .fav__mark { display: grid; place-items: center; color: var(--c); pointer-events: none; }
  /* A favorite whose page is not open: its icon grey and dimmer; hover or focus brings the colour back. */
  .fav__img, .fav__mark { transition: filter var(--t-hover) var(--ease-out), opacity var(--t-hover) var(--ease-out); }
  .fav.is-closed .fav__img, .fav.is-closed .fav__mark { filter: grayscale(1); opacity: 0.55; }
  .fav.is-closed .fav__b:is(:hover, :focus-visible) .fav__img, .fav.is-closed .fav__b:is(:hover, :focus-visible) .fav__mark { filter: none; opacity: 1; }
  @media (prefers-reduced-motion: reduce) { .fav__img, .fav__mark { transition: none; } }
  .fav__dot {
    position: absolute;
    bottom: 6px;
    left: 50%;
    width: 4px;
    height: 4px;
    margin-left: -2px;
    border-radius: var(--r-pill);
    background: var(--ink-2);
    pointer-events: none;
  }
  .fav__x {
    position: absolute;
    top: -6px;
    right: -6px;
    width: 18px;
    height: 18px;
    border-radius: var(--r-pill);
    display: grid;
    place-items: center;
    background: var(--glass-strong);
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--glass-line), var(--sh-small);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--t-hover) var(--ease-out);
  }
  .fav__x::before { content: ''; position: absolute; inset: -3px; }
  .fav:hover .fav__x, .fav:focus-within .fav__x { opacity: 1; pointer-events: auto; }
  .is-dragging .fav__x { display: none; }
  /* The speaker: there while the page makes sound or is muted; a click mutes or unmutes it. */
  .fav__snd {
    position: absolute;
    bottom: -4px;
    right: -4px;
    width: 18px;
    height: 18px;
    border-radius: var(--r-pill);
    display: grid;
    place-items: center;
    background: var(--glass-strong);
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--glass-line), var(--sh-small);
  }
  .fav__snd::before { content: ''; position: absolute; inset: -3px; }
  .fav__snd.is-muted { color: var(--ink-3); }
  .fav__snd:hover { background: var(--well-2); color: var(--ink); }
  .fav__more {
    font-size: var(--text-label);
    color: var(--ink-2);
    font-variant-numeric: tabular-nums;
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .fav--slot { border-radius: var(--r-control); background: var(--well); box-shadow: inset 0 0 0 1px var(--control-line); }
  /* No favorites: one row of faint slots under a short hint. A carried tab lights them all, and the
     one it would land in the most. */
  /* One row whatever the width (slid away, the sidebar is a few pixels wide). */
  .favs.is-empty { position: relative; grid-auto-rows: 0; grid-template-rows: auto; row-gap: 0; overflow: hidden; }
  .is-empty .fav--slot { opacity: 0.55; box-shadow: none; transition: opacity var(--t-hover) var(--ease-out), background-color var(--t-hover) var(--ease-out); }
  .is-empty.is-ready .fav--slot { opacity: 1; background: var(--moss-tint); }
  .favs__hint { position: absolute; inset: 0; display: grid; place-items: center; font-size: var(--text-label); color: var(--ink-2); pointer-events: none; }
  .is-ready .favs__hint { color: var(--moss-ink); }
  .fav--slot.is-over, .is-empty.is-ready .fav--slot.is-over { background: var(--drop-over); box-shadow: inset 0 0 0 1.5px var(--moss); }
  /* The lifted tile follows the pointer: scale, green shadow (DESIGN.md Motion). */
  .ghost {
    position: fixed;
    z-index: 5;
    display: grid;
    place-items: center;
    pointer-events: none;
    transform: scale(1.06);
    border-radius: var(--r-control);
    background: var(--well-2);
    box-shadow: var(--lift-shadow);
  }
  @media (prefers-reduced-motion: reduce) {
    .ghost { transform: none; }
    .fav__b:active { transform: none; }
  }
</style>
