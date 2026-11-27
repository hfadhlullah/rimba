<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Search from '@lucide/svelte/icons/search';
  import X from '@lucide/svelte/icons/x';
  import { Lift } from './lift';
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import BoxCard from './BoxCard.svelte';
  import MovePicker from './MovePicker.svelte';
  import { on, send } from './bridge';
  import type { BoxItemInfo, BoxPage, CollectionInfo } from './messages';
  import { itemTitle } from './box';

  // The Box page (DESIGN.md "Box"): every save as a calm masonry of cards, in the categories
  // All, Unsorted and your collections. Rust owns the data and the window; this page asks for a
  // category (`box.query`), draws the answer (`box.page`) and sends what the user does: open,
  // move, remove, rename, delete. After any change Rust says `box.changed` and the page asks
  // again, so what it shows is always what is stored; the cards that moved slide to their place.
  const PAGE = 60;
  const COL_GAP = 16;
  const MIN_COL = 220;

  let visible = $state(false);
  let cat = $state('all');
  let q = $state('');
  let searching = $state(false);
  let items = $state<BoxItemInfo[]>([]);
  let more = $state(false);
  let all = $state(0);
  let unsorted = $state(0);
  let collections = $state<CollectionInfo[]>([]);
  let loaded = $state(false); // the first answer arrived
  let width = $state(960);
  let cur = $state<number | null>(null); // the card in the tab order
  let fresh = $state<number | null>(null);
  let viewer = $state<BoxItemInfo | null>(null);
  let picker = $state<
    | { kind: 'move'; x: number; y: number; item: BoxItemInfo }
    | { kind: 'col'; x: number; y: number; col: CollectionInfo }
    | null
  >(null);
  let adding = $state(false);
  let newName = $state('');
  let renaming = $state<number | null>(null);
  let renameText = $state('');
  let dragId = $state<number | null>(null);
  let overCat = $state<string | null>(null);
  let caught = $state<string | null>(null);

  let seq = 0;
  let waiting = false; // an answer to a "more cards" ask is on its way
  let animateNext = false; // the next answer is a change of the same list: slide what moved
  let selectNamed = ''; // a collection just created from "+ New": show it when it arrives
  let focusAfter: number | null = null;
  let scroller: HTMLElement | undefined = $state();
  let fadeTop = $state(false);
  let fadeBottom = $state(false);
  // A soft fade at the top or bottom edge shows only when there is more to scroll to.
  function fades() {
    if (!scroller) return;
    fadeTop = scroller.scrollTop > 0;
    fadeBottom = scroller.scrollTop + scroller.clientHeight < scroller.scrollHeight - 1;
  }
  $effect(() => {
    void items.length;
    queueMicrotask(fades);
  });
  let board: HTMLElement | undefined = $state();
  let sentinel: HTMLElement | undefined = $state();
  let searchInput: HTMLInputElement | undefined = $state();
  let addInput: HTMLInputElement | undefined = $state();
  let renameInput: HTMLInputElement | undefined = $state();
  let freshTimer: ReturnType<typeof setTimeout> | undefined;

  const marks = window as unknown as Record<string, unknown>;
  const stamp = () => performance.timeOrigin + performance.now();
  const reduced = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

  // ---- asking Rust

  function ask(opts: { limit?: number; focus?: number | null } = {}) {
    seq += 1;
    const p: Record<string, string> = {
      cat,
      q: q.trim(),
      limit: String(opts.limit ?? Math.max(PAGE, items.length)),
      seq: String(seq)
    };
    if (opts.focus != null) p.focus = String(opts.focus);
    send('box.query', p);
  }

  /** The same list again (something changed): its cards slide to their new places. */
  function reload() {
    animateNext = true;
    ask();
  }

  /** A different category or search: start at the top. */
  function show(next?: string) {
    if (next !== undefined) cat = next;
    animateNext = false;
    if (scroller) scroller.scrollTop = 0;
    ask({ limit: PAGE });
  }

  function rects(): Map<string, DOMRect> {
    const m = new Map<string, DOMRect>();
    board?.querySelectorAll<HTMLElement>('[data-card]').forEach((el) => m.set(el.dataset.card!, el.getBoundingClientRect()));
    return m;
  }

  async function apply(d: BoxPage) {
    const before = animateNext && !reduced() ? rects() : null;
    animateNext = false;
    waiting = false;
    const wanted = selectNamed ? collections.length : -1;
    items = d.items;
    more = d.more;
    all = d.all;
    unsorted = d.unsorted;
    const known = new Set(collections.map((c) => c.id));
    collections = d.collections;
    if (d.cat !== cat) cat = d.cat; // the collection is gone: Rust shows All
    loaded = true;
    if (cur == null || !items.some((i) => i.id === cur)) cur = items[0]?.id ?? null;
    if (selectNamed) {
      const made = d.collections.find((c) => !known.has(c.id) && c.name === selectNamed) ?? d.collections.find((c) => c.name === selectNamed);
      selectNamed = '';
      if (made && wanted >= 0) return show(String(made.id));
    }
    await tick();
    if (before) {
      board?.querySelectorAll<HTMLElement>('[data-card]').forEach((el) => {
        const b = before.get(el.dataset.card!);
        if (!b) return;
        const r = el.getBoundingClientRect();
        const dx = b.left - r.left;
        const dy = b.top - r.top;
        if (dx || dy) el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], { duration: 260, easing: 'cubic-bezier(0.77, 0, 0.175, 1)' });
      });
    }
    const target = d.focus ?? focusAfter;
    focusAfter = null;
    if (target != null) focusCard(target, d.focus != null);
    requestAnimationFrame(() => {
      marks.__boxPaintedAt = stamp();
      marks.__boxCards = items.length;
    });
    // The sentinel may still be in view after a short answer: ask for more.
    checkMore();
  }

  function focusCard(id: number, ring = false) {
    cur = id;
    tick().then(() => {
      const el = board?.querySelector<HTMLElement>(`[data-id="${id}"]`);
      if (!el) return;
      el.scrollIntoView({ block: 'center', behavior: 'instant' as ScrollBehavior });
      el.focus({ preventScroll: true });
      if (ring) {
        fresh = id;
        clearTimeout(freshTimer);
        freshTimer = setTimeout(() => (fresh = null), 2400);
      }
    });
  }

  function checkMore() {
    fades();
    if (!more || waiting || !sentinel || !scroller || q.trim()) return;
    const r = sentinel.getBoundingClientRect();
    const s = scroller.getBoundingClientRect();
    if (r.top < s.bottom + 600) {
      waiting = true;
      animateNext = false;
      ask({ limit: items.length + PAGE });
    }
  }

  // ---- layout: masonry

  const cols = $derived(Math.max(2, Math.min(5, Math.floor((width + COL_GAP) / (MIN_COL + COL_GAP + 16)))));
  const colW = $derived((width - (cols - 1) * COL_GAP) / cols);

  function estimate(it: BoxItemInfo, w: number): number {
    if (it.kind === 'image') return it.imageW > 0 ? (w * it.imageH) / it.imageW : w * 0.75;
    if (it.kind === 'quote') return 100 + Math.min(it.text.length, 400) * 1.5;
    if (it.kind === 'file') return 110;
    return w * 0.625 + 96;
  }

  // Cards go to the shortest column, in order: what is added at the end never moves what is there.
  const columns = $derived.by(() => {
    const out: BoxItemInfo[][] = Array.from({ length: cols }, () => []);
    const heights = new Array(cols).fill(0);
    for (const it of items) {
      const k = heights.indexOf(Math.min(...heights));
      out[k].push(it);
      heights[k] += estimate(it, colW) + COL_GAP;
    }
    return out;
  });

  // ---- what the user does

  function openCard(it: BoxItemInfo) {
    cur = it.id;
    if (it.kind === 'file') send('box.file', { id: String(it.id) });
    else if (it.kind === 'link' || it.kind === 'page') send('box.tab', { id: String(it.id) });
    else viewer = it;
  }

  function removeCard(it: BoxItemInfo) {
    // Focus goes to the next card (else the one before) once the answer has come.
    const order = Array.from(board?.querySelectorAll<HTMLElement>('[data-id]') ?? []).map((e) => +e.dataset.id!);
    const i = order.indexOf(it.id);
    focusAfter = order[i + 1] ?? order[i - 1] ?? null;
    send('box.remove', { id: String(it.id) });
  }

  function openMenu(it: BoxItemInfo, x: number, y: number) {
    cur = it.id;
    picker = { kind: 'move', x, y, item: it };
  }

  function pickMove(it: BoxItemInfo, key: string) {
    picker = null;
    send('box.move', { id: String(it.id), to: key === 'unsorted' ? '0' : key });
    focusAfter = it.id;
  }

  function moveOptions(it: BoxItemInfo) {
    return [
      { key: 'unsorted', label: 'Unsorted', checked: it.collection === null },
      ...collections.map((c) => ({ key: String(c.id), label: c.name, checked: it.collection === c.id }))
    ];
  }

  function newCollectionFor(it: BoxItemInfo, name: string) {
    picker = null;
    send('box.newcol', { name, item: String(it.id) });
  }

  async function startAdd() {
    adding = true;
    await tick();
    addInput?.focus();
  }

  function finishAdd(commit: boolean) {
    const n = newName.trim();
    adding = false;
    newName = '';
    if (commit && n) {
      selectNamed = n;
      send('box.newcol', { name: n });
    }
  }

  async function startRename(c: CollectionInfo) {
    picker = null;
    renaming = c.id;
    renameText = c.name;
    await tick();
    renameInput?.focus();
    renameInput?.select();
  }

  function finishRename(commit: boolean) {
    const id = renaming;
    const n = renameText.trim();
    renaming = null;
    if (commit && id != null && n) send('box.rename', { id: String(id), name: n });
  }

  function colMenu(c: CollectionInfo, x: number, y: number) {
    picker = { kind: 'col', x, y, col: c };
  }

  function pickCol(c: CollectionInfo, key: string) {
    picker = null;
    if (key === 'rename') startRename(c);
    else if (key === 'delete') send('box.delcol', { id: String(c.id) });
  }

  async function toggleSearch(on: boolean) {
    searching = on;
    if (on) {
      await tick();
      searchInput?.focus();
    } else if (q) {
      q = '';
      show();
    }
  }

  function typed() {
    // The search is asked for at once: Rust answers in a few milliseconds.
    show();
  }

  function leave() {
    send('box.close', { back: '1' });
  }

  // ---- dragging a card

  // The concept's pointer lift: the card follows the pointer with a lag and a tilt (lift.ts), its
  // source dims to 0.35, and the collections show a target tint; over one a moss wash. Released on
  // one the card shrinks into it and moves there. Carried out of the Box window, the flyer window
  // carries it (`drag.out`): to the sidebar's tab list it opens as a tab.
  type CardDrag = { id: number; pointer: number; x0: number; y0: number; started: boolean; wrap: HTMLElement; ghost?: HTMLElement; lift?: Lift; out: boolean; cx: number; cy: number; rect: DOMRect };
  let cd: CardDrag | null = null;
  // Where the sidebar's right edge is while it is out for a card (Rust says): over it the card is out of the Box.
  let sideEdge = 48;
  let suppressClick = false;

  function cardDown(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest('.card__x, [data-nodrag]')) return;
    const wrap = (e.target as HTMLElement).closest<HTMLElement>('.cardwrap');
    if (!wrap || !board?.contains(wrap)) return;
    const rect = wrap.getBoundingClientRect();
    cd = { id: +wrap.dataset.card!, pointer: e.pointerId, x0: e.clientX, y0: e.clientY, started: false, wrap, out: false, cx: e.screenX - e.clientX + rect.left + rect.width / 2, cy: e.screenY - e.clientY + rect.top + rect.height / 2, rect };
    window.addEventListener('pointermove', cardMove);
    window.addEventListener('pointerup', cardUp, { once: true });
    window.addEventListener('pointercancel', cardCancel, { once: true });
    window.addEventListener('keydown', cardEsc, true);
  }

  function cardMove(e: PointerEvent) {
    const d = cd;
    if (!d || e.pointerId !== d.pointer) return;
    if (!d.started) {
      if (Math.hypot(e.clientX - d.x0, e.clientY - d.y0) < 5) return;
      d.started = true;
      dragId = d.id;
      const g = d.wrap.cloneNode(true) as HTMLElement;
      g.classList.add('lift');
      document.body.appendChild(g);
      d.ghost = g;
      d.lift = new Lift(g, d.rect.left + d.rect.width / 2, d.rect.top + d.rect.height / 2, d.rect.width, d.rect.height);
      d.wrap.style.opacity = '0.35';
    }
    d.lift?.moveTo(e.clientX, e.clientY);
    // Out of the window, over the sidebar, or within 48 px of its left edge: the flyer carries it and the sidebar opens.
    const out = e.clientX < sideEdge || e.clientY < 0 || e.clientX > window.innerWidth || e.clientY > window.innerHeight;
    if (out) {
      send('drag.out', { kind: 'card', id: String(d.id), x: String(e.screenX), y: String(e.screenY), sx: String(d.cx), sy: String(d.cy) });
      d.out = true;
      overCat = null;
      if (d.ghost) d.ghost.style.visibility = 'hidden';
      return;
    }
    if (d.out) {
      d.out = false;
      send('drag.in');
      if (d.ghost) d.ghost.style.visibility = '';
    }
    const k = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-cat]')?.dataset.cat ?? null;
    overCat = k && k !== 'all' ? k : null;
  }

  function cardFinish() {
    window.removeEventListener('pointermove', cardMove);
    window.removeEventListener('pointercancel', cardCancel);
    window.removeEventListener('keydown', cardEsc, true);
  }

  function cardClean(d: CardDrag) {
    d.lift?.remove();
    d.ghost?.remove();
    d.wrap.style.opacity = '';
    dragId = null;
    overCat = null;
  }

  function cardUp(e: PointerEvent) {
    const d = cd;
    cd = null;
    cardFinish();
    if (!d?.started) return;
    suppressClick = true;
    setTimeout(() => (suppressClick = false), 0);
    if (d.out) {
      send('drag.end', { x: String(e.screenX), y: String(e.screenY), cancel: '0' });
      cardClean(d);
      return;
    }
    const key = overCat;
    const col = key ? document.querySelector<HTMLElement>(`[data-cat="${key}"]`) : null;
    if (key && col && d.lift) {
      // The card shrinks into the collection; its name pulses; the card leaves and the masonry closes up.
      const r = col.getBoundingClientRect();
      d.lift.land(r, { scale: 0.2, fade: true, ms: 240 }, () => {
        cardClean(d);
        caught = key;
        setTimeout(() => (caught = null), 400);
        send('box.move', { id: String(d.id), to: key === 'unsorted' ? '0' : key });
      });
      return;
    }
    // Released elsewhere: it goes back where it was.
    d.lift?.land(d.rect, { scale: 1, ms: 200 }, () => cardClean(d));
  }

  function cardCancel() {
    const d = cd;
    cd = null;
    cardFinish();
    if (!d?.started) return;
    if (d.out) send('drag.end', { x: '0', y: '0', cancel: '1' });
    d.lift?.land(d.rect, { scale: 1, ms: 200 }, () => cardClean(d));
  }

  // Esc puts the card back (it does not leave the Box while a card is held).
  function cardEsc(e: KeyboardEvent) {
    if (e.key === 'Escape' && cd?.started) {
      e.preventDefault();
      e.stopPropagation();
      cardCancel();
    }
  }

  // ---- the keyboard

  function neighbour(from: HTMLElement, dir: 'left' | 'right' | 'up' | 'down'): HTMLElement | null {
    const a = from.getBoundingClientRect();
    const ax = a.left + a.width / 2;
    const ay = a.top + a.height / 2;
    let best: HTMLElement | null = null;
    let bestScore = Infinity;
    board?.querySelectorAll<HTMLElement>('button.card').forEach((el) => {
      if (el === from) return;
      const b = el.getBoundingClientRect();
      const bx = b.left + b.width / 2;
      const by = b.top + b.height / 2;
      const dx = bx - ax;
      const dy = by - ay;
      const along = dir === 'left' ? -dx : dir === 'right' ? dx : dir === 'up' ? -dy : dy;
      if (along <= 4) return;
      const across = dir === 'left' || dir === 'right' ? Math.abs(dy) : Math.abs(dx);
      const score = along + across * 3;
      if (score < bestScore) {
        bestScore = score;
        best = el;
      }
    });
    return best;
  }

  function cardKey(e: KeyboardEvent, it: BoxItemInfo) {
    const el = e.currentTarget as HTMLElement;
    const dirs: Record<string, 'left' | 'right' | 'up' | 'down'> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };
    if (dirs[e.key]) {
      e.preventDefault();
      const n = neighbour(el, dirs[e.key]);
      if (n) {
        cur = +n.dataset.id!;
        n.focus();
      }
    } else if (e.key === 'm' || e.key === 'M') {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      openMenu(it, r.left + 24, r.top + 24);
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      removeCard(it);
    } else if (e.key === 'Home') {
      e.preventDefault();
      board?.querySelector<HTMLElement>('button.card')?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      Array.from(board?.querySelectorAll<HTMLElement>('button.card') ?? []).at(-1)?.focus();
    }
  }

  function onKey(e: KeyboardEvent) {
    marks.__boxKeyAt = performance.timeOrigin + e.timeStamp; // for the speed check (g28)
    if (e.key === 'Escape') {
      e.preventDefault();
      if (picker) picker = null;
      else if (viewer) viewer = null;
      else if (adding) finishAdd(false);
      else if (renaming != null) finishRename(false);
      else if (searching) toggleSearch(false);
      else leave();
      return;
    }
    const typing = e.target instanceof HTMLInputElement;
    if (typing || picker || viewer) return;
    if ((e.key === '/' || (e.key === 'f' && e.ctrlKey)) && all > 0) {
      e.preventDefault();
      toggleSearch(true);
    } else if (['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(e.key) && !(e.target as HTMLElement).closest?.('button.card')) {
      // The keyboard is on the page, not on a card: the arrows go to the first card.
      const el = board?.querySelector<HTMLElement>(`[data-id="${cur}"]`) ?? board?.querySelector<HTMLElement>('button.card');
      if (el) {
        e.preventDefault();
        el.focus();
      }
    }
  }

  function tabKey(e: KeyboardEvent) {
    const tabs = Array.from((e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role="tab"]'));
    const i = tabs.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    let next = -1;
    if (e.key === 'ArrowRight') next = (i + 1) % tabs.length;
    else if (e.key === 'ArrowLeft') next = (i - 1 + tabs.length) % tabs.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = tabs.length - 1;
    if (next >= 0) {
      e.preventDefault();
      tabs[next].focus();
    }
  }

  function opened(d: { focus: number | null }) {
    visible = true;
    cat = 'all';
    q = '';
    searching = false;
    picker = null;
    viewer = null;
    adding = false;
    renaming = null;
    fresh = null;
    if (scroller) scroller.scrollTop = 0;
    marks.__boxOpenAt = stamp();
    animateNext = false;
    ask({ limit: PAGE, focus: d.focus });
    // The keyboard is on the page (Esc, "/" and the arrows work) without a ring on anything.
    tick().then(() => scroller?.focus({ preventScroll: true }));
  }

  onMount(() => {
    const offs = [
      on('box.open', opened),
      on('tabs.target', (d) => (sideEdge = d.on ? Math.max(48, d.edge) : 48)),
      on('box.closed', () => {
        visible = false;
        picker = null;
        viewer = null;
      }),
      on('box.page', (d) => {
        if (d.seq === seq) void apply(d);
      }),
      on('box.changed', () => {
        if (visible) reload();
      })
    ];
    // The column count follows the width; the cards are drawn again in their new columns, so a
    // card that has the keyboard gets it back.
    const ro = new ResizeObserver(async () => {
      const w = board?.clientWidth;
      if (!board || !w || w === width) return;
      const had = (document.activeElement as HTMLElement | null)?.closest?.('.card') ? (document.activeElement as HTMLElement).dataset.id : null;
      width = w;
      if (had) {
        await tick();
        board.querySelector<HTMLElement>(`[data-id="${had}"]`)?.focus({ preventScroll: true });
      }
    });
    if (board) ro.observe(board);
    const io = new IntersectionObserver(() => checkMore(), { root: scroller, rootMargin: '600px' });
    if (sentinel) io.observe(sentinel);
    return () => {
      offs.forEach((off) => off());
      ro.disconnect();
      io.disconnect();
      clearTimeout(freshTimer);
    };
  });

  const heading = $derived(cat === 'all' ? 'All' : cat === 'unsorted' ? 'Unsorted' : (collections.find((c) => String(c.id) === cat)?.name ?? 'Collection'));
  const empty = $derived(loaded && items.length === 0);
</script>

<svelte:window onkeydown={onKey} />

<!-- The scroller takes the keyboard when the Box opens, so Esc and the arrows work at once. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="boxpage" class:fade-top={fadeTop} class:fade-bottom={fadeBottom} bind:this={scroller} tabindex="-1" onscroll={checkMore} role="region" aria-label="Box">
  <div class="boxpage__in">
    <h1 class="sr-only">{heading}, {items.length} {items.length === 1 ? 'item' : 'items'}</h1>
    {#if loaded && all > 0}
      <div class="boxbar">
        <div class="cols" role="tablist" aria-label="Collections" tabindex="-1" onkeydown={tabKey}>
          {#snippet catTab(key: string, label: string, n: number, c?: CollectionInfo)}
            {#if c && renaming === c.id}
              <input
                bind:this={renameInput}
                class="col col--field"
                bind:value={renameText}
                maxlength="40"
                aria-label="Rename {c.name}"
                spellcheck="false"
                autocomplete="off"
                onkeydown={(e) => {
                  e.stopPropagation();
                  if (e.key === 'Enter') finishRename(true);
                  else if (e.key === 'Escape') finishRename(false);
                }}
                onblur={() => finishRename(true)}
              />
            {:else}
              <button
                class="col"
                class:is-target={dragId !== null && key !== 'all'}
                class:is-over={overCat === key}
                class:is-catch={caught === key}
                role="tab"
                aria-selected={cat === key}
                tabindex={cat === key ? 0 : -1}
                data-cat={key}
                onclick={() => cat !== key && show(key)}
                ondblclick={() => c && startRename(c)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  if (c) colMenu(c, e.clientX, e.clientY);
                }}
                onkeydown={(e) => {
                  if (c && (e.key === 'F2' || e.key === 'ContextMenu')) {
                    e.preventDefault();
                    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                    colMenu(c, r.left, r.bottom);
                  }
                }}
              >
                {label} <span class="col__n num">{n}</span>
              </button>
            {/if}
          {/snippet}
          {@render catTab('all', 'All', all)}
          {@render catTab('unsorted', 'Unsorted', unsorted)}
          {#each collections as c (c.id)}
            {@render catTab(String(c.id), c.name, c.count, c)}
          {/each}
          {#if adding}
            <input
              bind:this={addInput}
              class="col col--field"
              bind:value={newName}
              maxlength="40"
              placeholder="Name"
              aria-label="Name of the new collection"
              spellcheck="false"
              autocomplete="off"
              onkeydown={(e) => {
                e.stopPropagation();
                if (e.key === 'Enter') finishAdd(true);
                else if (e.key === 'Escape') finishAdd(false);
              }}
              onblur={() => finishAdd(!!newName.trim())}
            />
          {:else}
            <button class="col col--new" onclick={startAdd} aria-label="New collection">+ New</button>
          {/if}
        </div>
        <div class="boxbar__tools">
          {#if searching}
            <input
              bind:this={searchInput}
              class="boxbar__search"
              type="search"
              bind:value={q}
              placeholder="Search the Box"
              aria-label="Search the Box"
              spellcheck="false"
              autocomplete="off"
              oninput={typed}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.stopPropagation();
                  e.preventDefault();
                  toggleSearch(false);
                } else if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  (board?.querySelector('button.card') as HTMLElement | null)?.focus();
                }
              }}
            />
          {/if}
          <button class="ib" aria-label="Search the Box" aria-pressed={searching} title="Search (/)" onclick={() => toggleSearch(!searching)}>
            <Search size={20} strokeWidth={1.6} />
          </button>
        </div>
      </div>
    {/if}

    {#if empty && all === 0}
      <div class="empty" data-empty="box">
        <div class="empty__art" aria-hidden="true"><i></i><i></i><span></span></div>
        <h2>Nothing saved yet</h2>
        <p>Drop anything on the right edge.</p>
      </div>
    {:else if empty && q.trim()}
      <div class="empty" data-empty="search"><h2>No matches</h2><p>Nothing in {heading} has “{q.trim()}”.</p></div>
    {:else if empty}
      <div class="empty" data-empty="cat"><h2>Nothing in {heading}</h2><p>Drag cards onto its name to move them here.</p></div>
    {/if}

    <!-- The board only forwards the pointer press that starts a card drag; its cards are the buttons. -->
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div
      bind:this={board}
      class="board"
      id="board"
      onpointerdown={cardDown}
      onclickcapture={(e) => { if (suppressClick) { e.stopPropagation(); e.preventDefault(); } }}
      role="tabpanel"
      aria-label={heading}
      style:grid-template-columns="repeat({cols}, minmax(0, 1fr))"
      hidden={empty}
    >
      {#each columns as col, k (k)}
        <div class="board__col">
          {#each col as it (it.id)}
            <BoxCard
              item={it}
              current={cur === it.id}
              fresh={fresh === it.id}
              onopen={() => openCard(it)}
              onmenu={(x, y) => openMenu(it, x, y)}
              onremove={() => removeCard(it)}
              onkey={(e) => cardKey(e, it)}
            />
          {/each}
        </div>
      {/each}
    </div>
    <div bind:this={sentinel} class="sentinel" aria-hidden="true"></div>
  </div>

  {#if picker?.kind === 'move'}
    {@const it = picker.item}
    <MovePicker
      x={picker.x}
      y={picker.y}
      title="Move to"
      options={moveOptions(it)}
      allowNew
      onpick={(k) => pickMove(it, k)}
      onnew={(n) => newCollectionFor(it, n)}
      onclose={() => {
        picker = null;
        focusCard(it.id);
      }}
    />
  {:else if picker?.kind === 'col'}
    {@const c = picker.col}
    <MovePicker
      x={picker.x}
      y={picker.y}
      title={c.name}
      options={[{ key: 'rename', label: 'Rename' }, { key: 'delete', label: 'Delete' }]}
      onpick={(k) => pickCol(c, k)}
      onclose={() => (picker = null)}
    />
  {/if}

  {#if viewer}
    {@const v = viewer}
    <div class="viewer" role="dialog" aria-modal="true" aria-label={itemTitle(v)}>
      <!-- `v` is derived from `viewer`: read its id before clearing `viewer` (after, `v` is null and
         the handler throws before it sends anything: "Open <host>" did nothing on 7584ad8). -->
      <button class="viewer__scrim" tabindex="-1" aria-label="Close" onclick={() => { const id = v.id; viewer = null; focusCard(id); }}></button>
      <figure class="viewer__body" class:viewer__body--quote={v.kind === 'quote'}>
        {#if v.kind === 'image' && v.image}
          <img src="rimba://ui/_box/{v.image}" alt={v.title} />
        {:else}
          <blockquote>{v.text}</blockquote>
        {/if}
        <figcaption>
          <span class="viewer__t">{v.kind === 'quote' ? (v.host || 'Quote') : (v.title || v.host)}</span>
          {#if v.url}
            <button class="viewer__open" onclick={() => { const id = v.id; viewer = null; send('box.tab', { id: String(id) }); }}>
              <span>Open {v.host || 'the page'}</span>
              <ExternalLink size={16} strokeWidth={1.7} />
            </button>
          {/if}
        </figcaption>
      </figure>
      <button class="viewer__x ib" aria-label="Close" title="Close (Esc)" onclick={() => { const id = v.id; viewer = null; focusCard(id); }}>
        <X size={20} strokeWidth={1.6} />
      </button>
    </div>
  {/if}
</div>

<style>
  /* An overlay view paints solid, so the Box is its own paper: `--box-bg`, filling its window. */
  :global(html), :global(body) { background: var(--box-bg); }
  .boxpage {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: none;
    background: var(--box-bg);
    color: var(--ink);
    padding: 0 var(--s-6) var(--s-8);
    font-family: var(--font-ui);
    outline: none;
  }
  .boxpage.fade-top { -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) 100%); mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) 100%); }
  .boxpage.fade-bottom { -webkit-mask-image: linear-gradient(to bottom, var(--mask-ink) 0, var(--mask-ink) calc(100% - 24px), transparent 100%); mask-image: linear-gradient(to bottom, var(--mask-ink) 0, var(--mask-ink) calc(100% - 24px), transparent 100%); }
  .boxpage.fade-top.fade-bottom { -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) calc(100% - 24px), transparent 100%); mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) calc(100% - 24px), transparent 100%); }
  :global(.lift) { position: fixed; z-index: 20; pointer-events: none; box-shadow: var(--lift-shadow); border-radius: var(--r-card); will-change: transform; }
  .boxpage__in { width: min(1180px, 100%); margin: 0 auto; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .num { font-variant-numeric: tabular-nums; }

  /* The header stays at the top while the cards scroll under it: a card can always be dropped on a category. */
  .boxbar { position: sticky; top: 0; z-index: 3; display: flex; align-items: center; gap: var(--s-4); margin: 0 calc(var(--s-3) * -1) var(--s-2); padding: var(--s-5) var(--s-3) var(--s-3); background: var(--box-bg); }
  .boxbar__tools { margin-inline-start: auto; display: flex; align-items: center; gap: var(--s-1); }
  .boxbar__search {
    width: 240px;
    min-height: 40px;
    padding-inline: var(--s-3);
    border: 0;
    border-radius: var(--r-control);
    background: var(--chip);
    box-shadow: inset 0 0 0 1px var(--control-line);
    outline: none;
    user-select: text;
    -webkit-user-select: text;
    animation: searchIn 200ms var(--ease-out) 1;
  }
  .boxbar__search:focus-visible { outline: 2px solid var(--focus); outline-offset: 1px; }
  .boxbar__search::-webkit-search-cancel-button { display: none; }
  @keyframes searchIn { from { opacity: 0; transform: translateX(8px); } to { opacity: 1; transform: none; } }
  .ib { display: grid; place-items: center; width: var(--target); height: var(--target); border-radius: var(--r-control); color: var(--ink-2); }
  .ib[aria-pressed='true'] { color: var(--ink); background: var(--well); }
  .ib:active { transform: scale(.94); transition: transform var(--t-press) var(--ease-out); }
  @media (hover: hover) and (pointer: fine) { .ib:hover { background: var(--well); color: var(--ink); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); } }

  .cols { display: flex; flex-wrap: wrap; gap: var(--s-1); min-width: 0; }
  .col {
    position: relative;
    min-height: 40px;
    padding-inline: var(--s-3);
    border-radius: var(--r-control);
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    background: transparent;
    color: var(--ink-2);
    white-space: nowrap;
  }
  .col__n { color: var(--ink-3); font-size: var(--text-label); }
  /* selected: full ink and a short moss underline; nothing filled, nothing outlined */
  .col[aria-selected='true'] { color: var(--ink); }
  .col[aria-selected='true'] .col__n { color: var(--ink-2); }
  .col[aria-selected='true']::after { content: ''; position: absolute; left: var(--s-3); bottom: 4px; width: 18px; height: 2px; border-radius: 2px; background: var(--moss); }
  .col.is-target { background: var(--well); }
  .col.is-over { background: var(--drop-over); color: var(--moss-ink); }
  .col.is-catch { animation: catchChip 360ms var(--ease-out) 1; }
  @keyframes catchChip { 0%, 100% { transform: none; } 35% { transform: scale(1.08); } }
  .col:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .col--field { width: 160px; border: 0; background: var(--chip); box-shadow: inset 0 0 0 1px var(--control-line); outline: none; color: var(--ink); user-select: text; -webkit-user-select: text; }
  .col--field:focus-visible { outline: 2px solid var(--focus); outline-offset: 1px; }
  .col--new { color: var(--ink-3); }
  @media (hover: hover) and (pointer: fine) { .col:not([aria-selected='true'], .col--field):hover { color: var(--ink); background: var(--well); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); } }

  .board { display: grid; gap: var(--s-4); align-items: start; }
  .board[hidden] { display: none; }
  .board__col { display: flex; flex-direction: column; gap: var(--s-4); min-width: 0; }
  .sentinel { height: 1px; }

  .empty { display: grid; justify-items: start; gap: var(--s-4); padding: var(--s-7) 0; max-width: 420px; }
  .empty__art { width: 120px; height: 96px; position: relative; }
  .empty__art i { position: absolute; border-radius: var(--r-thumb); background: var(--chip); box-shadow: var(--sh-card); }
  .empty__art i:nth-child(1) { width: 56px; height: 72px; left: 0; top: 16px; transform: rotate(-6deg); }
  .empty__art i:nth-child(2) { width: 56px; height: 56px; left: 36px; top: 0; transform: rotate(4deg); background: var(--well); }
  .empty__art span { position: absolute; right: 0; top: 8px; width: 24px; height: 80px; border-radius: var(--r-control) 0 0 var(--r-control); box-shadow: inset 0 0 0 1.5px var(--moss); }
  .empty h2 { margin: 0; font-family: var(--font-display); font-weight: var(--w-regular); font-size: 2rem; line-height: 1.05; }
  .empty p { margin: 0; color: var(--ink-2); font-size: var(--text-body); }

  /* A picture or a quote, large, over the Box. */
  .viewer { position: fixed; inset: 0; z-index: 8; display: grid; place-items: center; padding: var(--s-6); animation: viewIn 200ms var(--ease-out) 1; }
  @keyframes viewIn { from { opacity: 0; } to { opacity: 1; } }
  .viewer__scrim { position: absolute; inset: 0; background: var(--box-bg); opacity: 0.96; cursor: default; }
  .viewer__body { position: relative; margin: 0; display: grid; gap: var(--s-4); justify-items: start; max-width: min(1000px, 100%); max-height: 100%; }
  .viewer__body img { display: block; max-width: 100%; max-height: calc(100vh - 160px); border-radius: var(--r-card); box-shadow: var(--sh-float); object-fit: contain; }
  .viewer__body--quote { max-width: 720px; }
  .viewer__body blockquote { margin: 0; font-family: var(--font-display); font-size: 2.25rem; line-height: 1.1; letter-spacing: -0.01em; overflow-wrap: anywhere; max-height: calc(100vh - 200px); overflow-y: auto; scrollbar-width: none; }
  .viewer__body figcaption { display: flex; align-items: center; gap: var(--s-4); color: var(--ink-2); font-size: var(--text-label); }
  .viewer__t { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .viewer__open { display: inline-flex; align-items: center; gap: var(--s-2); min-height: 40px; padding-inline: var(--s-3); border-radius: var(--r-control); color: var(--ink); background: var(--chip); box-shadow: var(--sh-small); }
  .viewer__x { position: absolute; top: var(--s-4); right: var(--s-4); }

  @media (max-width: 72rem) { .boxpage { padding-inline: var(--s-5); } }
  @media (prefers-reduced-motion: reduce) {
    .viewer, .boxbar__search { animation: none; }
    .col:active, .ib:active { transform: none; }
  }
</style>
