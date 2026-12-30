<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Globe from '@lucide/svelte/icons/globe';
  import Search from '@lucide/svelte/icons/search';
  import RimbaMark from './RimbaMark.svelte';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import Pin from '@lucide/svelte/icons/pin';
  import PinOff from '@lucide/svelte/icons/pin-off';
  import ZoomIn from '@lucide/svelte/icons/zoom-in';
  import ZoomOut from '@lucide/svelte/icons/zoom-out';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Clock from '@lucide/svelte/icons/clock';
  import Star from '@lucide/svelte/icons/star';
  import Inbox from '@lucide/svelte/icons/inbox';
  import Box from '@lucide/svelte/icons/box';
  import ImageIcon from '@lucide/svelte/icons/image';
  import LinkIcon from '@lucide/svelte/icons/link';
  import Quote from '@lucide/svelte/icons/quote';
  import Bookmark from '@lucide/svelte/icons/bookmark';
  import File from '@lucide/svelte/icons/file';
  import SettingsIcon from '@lucide/svelte/icons/settings';
  import { on, send } from './bridge';
  import Tooltip from './Tooltip.svelte';
  import type { BoxItemInfo, CmdHit, FavInfo, TabInfo, SpaceInfo } from './messages';
  import { glyphColor, hostOf } from './glyph';
  import { itemTitle, kindLabel } from './box';

  // The command bar (DESIGN.md "Command bar"): Ctrl+T opens it for a new tab, Ctrl+L for this
  // tab. It is a window of its own, created hidden; Rust shows it once this page has rendered
  // the open and reported its height. Open tabs are matched here from `tabs.list`, history rows
  // come from Rust (`cmd.results`), and only the answer to the newest question is shown.

  type Kind = 'go' | 'fav' | 'tab' | 'box' | 'history' | 'action' | 'search';
  type Row = {
    key: string;
    kind: Kind;
    group: string | null;
    title: string;
    meta: string;
    favicon?: string;
    icon?: typeof Globe;
    /** A favorite shown as a square tile in the row of tiles (the empty bar). */
    tile?: boolean;
    url?: string;
    run: () => void;
  };
  type Action = { name: string; title: string; meta: string; icon: typeof Globe };

  const ACTIONS: Action[] = [
    { name: 'reopen', title: 'Reopen closed tab', meta: 'Ctrl+Shift+T', icon: Undo2 },
    { name: 'favorite', title: 'Add to Favorites', meta: '', icon: Star },
    { name: 'pin', title: 'Pin sidebar', meta: 'Ctrl+S', icon: Pin },
    { name: 'find', title: 'Find in page', meta: 'Ctrl+F', icon: Search },
    { name: 'zoom-in', title: 'Zoom in', meta: 'Ctrl+Plus', icon: ZoomIn },
    { name: 'zoom-out', title: 'Zoom out', meta: 'Ctrl+Minus', icon: ZoomOut },
    { name: 'zoom-reset', title: 'Reset zoom', meta: 'Ctrl+0', icon: RotateCcw },
    // The last two, so the empty bar (which shows the first few) is as it was: found by typing "box" or "save".
    { name: 'box', title: 'Open the Box', meta: 'Ctrl+B', icon: Box },
    { name: 'save', title: 'Save this page', meta: 'Ctrl+D', icon: Inbox },
    { name: 'settings', title: 'Open settings', meta: 'Ctrl+,', icon: SettingsIcon }
  ];

  // Typing shows up to 4 tabs and 4 saved things; the empty bar's lists are capped by CAPS below.
  const TAB_ROWS = 4; // tabs listed while typing
  const TILE_ROWS = 10; // tiles in the row (52 px and a gap each, in 640 px)
  const FAV_ROWS = 3; // favorites listed while typing
  // What the empty bar lists, [tabs, saves, actions], so it still fits at 800 px without
  // scrolling. With no saves it is as it was; with saves it makes room for the newest of them.
  const CAPS = { tiles: [3, 0, 2], tilesSaves: [2, 1, 1], plain: [4, 0, 3], plainSaves: [3, 2, 1] };
  const BOX_TYPING = 4; // saved things listed while typing

  let mode = $state<'new' | 'here'>('new');
  let query = $state('');
  let prefill = '';
  let pinned = $state(false);
  let shown = $state(false);
  let tabs = $state<TabInfo[]>([]);
  let activeTab = $state<number | null>(null);
  let favs = $state<FavInfo[]>([]);
  // Typing finds every space's tabs and favorites; the empty bar lists the shown space's.
  let spaces = $state<SpaceInfo[]>([]);
  let space = $state(0);
  let canFav = $state(false);
  let favInBar = $state(true); // Settings: Favorites in the command bar
  let engine = $state('DuckDuckGo'); // Settings: the search engine's name
  let history = $state<CmdHit[]>([]);
  let recent = $state<BoxItemInfo[]>([]); // the newest saves (the empty bar)
  let boxHits = $state<BoxItemInfo[]>([]); // what the Box found for the text
  let sel = $state(0);
  let seq = 0;
  let armed = false;
  let lastHeight = -1;
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLElement | undefined = $state();
  let inner: HTMLElement | undefined = $state();
  let foot: HTMLElement | undefined = $state();
  let fadeTop = $state(false);
  let fadeBottom = $state(false);

  const words = $derived(query.toLowerCase().split(/\s+/).filter(Boolean));
  const typing = $derived(words.length > 0);

  // The same rule as `normalize_url` in Rust, so what the bar offers is what Rust does.
  function isAddress(t: string): boolean {
    t = t.trim();
    return t.includes('://') || t.startsWith('about:') || t.startsWith('data:') || (!t.includes(' ') && (t.includes('.') || t.startsWith('localhost')));
  }

  const matches = (ws: string[], ...fields: string[]) => {
    const hay = fields.join(' ').toLowerCase();
    return ws.every((w) => hay.includes(w));
  };

  const rows: Row[] = $derived.by(() => {
    const out: Row[] = [];
    const q = query.trim();
    const addr = typing && isAddress(q);
    if (addr && q !== prefill) {
      out.push({
        key: 'go',
        kind: 'go',
        group: null,
        title: `Go to ${q.replace(/^https?:\/\//, '')}`,
        meta: '',
        icon: Globe,
        run: () => send('cmd.go', { url: q, mode, typed: '1' })
      });
    }
    // Favorites: a row of tiles when the field is empty, matching rows while typing.
    const favRows = (favInBar ? favs : [])
      .filter((f) => (typing ? matches(words, f.title, f.url, hostOf(f.url)) : f.space === space))
      .slice(0, typing ? FAV_ROWS : TILE_ROWS);
    const tiles = !typing && favRows.length > 0;
    for (const f of favRows) {
      out.push({
        key: `f${f.id}`,
        kind: 'fav',
        group: 'Favorites',
        title: f.title || hostOf(f.url),
        meta: typing ? hostOf(f.url) : '',
        favicon: f.favicon,
        icon: Star,
        tile: tiles,
        url: f.url,
        run: () => send('cmd.fav', { id: String(f.id) })
      });
    }
    // Tabs whose title holds the whole text come first, then titles holding every word, then
    // the rest (a match in the address); the list order is kept within each.
    const rank = (t: TabInfo) => (t.title.toLowerCase().includes(query.trim().toLowerCase()) ? 0 : matches(words, t.title) ? 1 : 2);
    const found = tabs
      .filter((t) => (typing ? matches(words, t.title, t.url, hostOf(t.url)) : t.space === space))
      .map((t, i) => ({ t, i, r: typing ? rank(t) : 0 }))
      .sort((a, b) => a.r - b.r || a.i - b.i)
      .map(({ t }) => t);
    // The empty bar keeps this tab in its few rows (it replaces the last one).
    const saves = !typing && recent.length > 0;
    const [tabCap, boxCap, actionCap] = CAPS[`${tiles ? 'tiles' : 'plain'}${saves ? 'Saves' : ''}` as keyof typeof CAPS];
    const tabLimit = typing ? TAB_ROWS : tabCap;
    const head = found.slice(0, tabLimit);
    const here = found.find((t) => t.id === activeTab);
    if (!typing && here && !head.includes(here)) head[tabLimit - 1] = here;
    const tabRows = head
      .map(
        (t): Row => ({
          key: `tab${t.id}`,
          kind: 'tab',
          group: 'Tabs',
          title: t.title || hostOf(t.url) || t.url || 'New tab',
          // A tab of another space says which: choosing it goes there.
          meta: t.id === activeTab ? 'This tab' : t.space !== space ? (spaces.find((s) => s.id === t.space)?.name ?? '') : hostOf(t.url),
          favicon: t.favicon,
          icon: Globe,
          run: () => send('cmd.tab', { id: String(t.id) })
        })
      );
    out.push(...tabRows);
    // Saved things: the newest while the field is empty, what the Box found while typing.
    const boxIcon = { image: ImageIcon, link: LinkIcon, quote: Quote, page: Bookmark, file: File } as Record<string, typeof Globe>;
    (typing ? boxHits : recent)
      .slice(0, typing ? BOX_TYPING : boxCap)
      .forEach((b) =>
        out.push({
          key: `b${b.id}`,
          kind: 'box',
          group: 'Box',
          title: itemTitle(b),
          meta: b.host || kindLabel(b),
          favicon: b.image ? `rimba://ui/_box/${b.image}` : undefined,
          icon: boxIcon[b.kind] ?? Inbox,
          run: () => send('cmd.box', { id: String(b.id) })
        })
      );
    if (typing) {
      // Rows from an older question that no longer match the text are dropped at once.
      history
        .filter((h) => matches(words, h.title, h.url))
        .slice(0, 6)
        .forEach((h) =>
          out.push({
            key: `h${h.url}`,
            kind: 'history',
            group: 'History',
            title: h.title || h.host || h.url,
            meta: h.host,
            icon: Clock,
            url: h.url,
            run: () => send('cmd.history', { url: h.url, mode })
          })
        );
    }
    // The empty bar shows only the first few actions so it fits without scrolling.
    let shownActions = 0;
    for (const a of ACTIONS) {
      if (a.name === 'favorite' && !canFav) continue;
      if (!typing && shownActions >= actionCap) break;
      shownActions += 1;
      const title = a.name === 'pin' && pinned ? 'Unpin sidebar' : a.title;
      if (typing && !matches(words, title)) continue;
      out.push({
        key: `a${a.name}`,
        kind: 'action',
        group: 'Actions',
        title,
        meta: a.meta,
        icon: a.name === 'pin' && pinned ? PinOff : a.icon,
        run: () => send('cmd.action', { name: a.name })
      });
    }
    if (typing && !addr) {
      out.push({
        key: 'search',
        kind: 'search',
        group: null,
        title: `Search the web for “${q}”`,
        meta: engine,
        icon: Search,
        run: () => send('cmd.go', { url: q, mode, typed: '0' })
      });
    }
    return out;
  });

  // Highlight each typed word, once, in the text it matched.
  function parts(text: string): { t: string; mark: boolean }[] {
    if (!words.length || !text) return [{ t: text, mark: false }];
    const lower = text.toLowerCase();
    const hit = new Array(text.length).fill(false);
    for (const w of words) {
      for (let i = lower.indexOf(w); i >= 0; i = lower.indexOf(w, i + w.length)) {
        for (let k = i; k < i + w.length; k++) hit[k] = true;
      }
    }
    const out: { t: string; mark: boolean }[] = [];
    for (let i = 0; i < text.length; i++) {
      const last = out[out.length - 1];
      if (last && last.mark === hit[i]) last.t += text[i];
      else out.push({ t: text[i], mark: hit[i] });
    }
    return out;
  }

  // Search rows are not highlighted (the text is the whole row); keep the others.
  const lit = (r: Row, text: string) => (r.kind === 'search' || r.kind === 'go' || text === 'This tab' ? [{ t: text, mark: false }] : parts(text));

  // The first row to select: tiles are reached with the arrow keys, so Enter on an empty bar
  // still means the first tab.
  const firstRow = () => Math.max(0, rows.findIndex((r) => !r.tile));

  function ask() {
    seq += 1;
    if (typing) send('cmd.query', { q: query.trim(), seq: String(seq) });
    else {
      history = [];
      boxHits = [];
    }
    sel = firstRow();
  }

  // Close from here: stop reacting to focus changes at once, not when Rust's answer arrives.
  function shut(back: boolean) {
    shown = false;
    armed = false;
    send('cmd.close', { back: back ? '1' : '0' });
  }

  // Prediction: when the top row is selected and is a history row, its address and the typed
  // text go to Rust after the text settles; Rust decides whether to load it early (sites visited
  // often, whose host starts with what was typed).
  let predicted = '';
  let predictTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const top = firstRow();
    const r = shown && sel === top ? rows[top] : undefined;
    const url = r && r.kind === 'history' && r.url ? r.url : '';
    const q = query.trim();
    clearTimeout(predictTimer);
    if (url === predicted) return;
    predictTimer = setTimeout(() => {
      if (url === predicted) return;
      predicted = url;
      send('cmd.predict', { url, q, mode });
    }, url ? 150 : 0);
  });

  function choose(i: number) {
    armed = false; // the window goes away because of the choice, not because focus moved
    rows[i]?.run();
  }

  function move(step: number) {
    if (!rows.length) return;
    let next = sel + step;
    // The tile row is one stop for Up and Down (Left and Right move inside it).
    let tileEnd = -1;
    rows.forEach((r, i) => r.tile && (tileEnd = i));
    if (tileEnd >= 0) {
      if (rows[sel]?.tile) next = step > 0 ? tileEnd + 1 : rows.length - 1;
      else if (step < 0 && next <= tileEnd) next = 0;
    }
    sel = (next + rows.length) % rows.length;
    tick().then(() => list?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }));
  }

  // Debug marks for the speed and ordering checks (g22): epoch ms of the last key and a log
  // of every answer (its sequence number and whether it was shown).
  const stamp = () => performance.timeOrigin + performance.now();
  const marks = window as unknown as Record<string, unknown>;
  // Drawn off-screen into a window of Rimba's own (`?osr`): see-through outside the panel, with a
  // shadow when a compositor runs (Rust sets `glass` and the margins --pm-*).
  if (location.search.includes('osr')) document.documentElement.classList.add('osr');

  function onKey(e: KeyboardEvent) {
    marks.__cmdKeyAt = performance.timeOrigin + e.timeStamp;
    if (e.key === 'ArrowDown' || (e.key === 'Tab' && !e.shiftKey)) {
      e.preventDefault();
      move(1);
    } else if (e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey)) {
      e.preventDefault();
      move(-1);
    } else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && rows[sel]?.tile) {
      e.preventDefault();
      const n = rows.filter((r) => r.tile).length;
      sel = (sel + (e.key === 'ArrowRight' ? 1 : -1) + n) % n;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      choose(sel);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      shut(true);
    }
  }

  // The window is as tall as what it shows (Rust caps it and the list scrolls past that).
  async function reportHeight(force = false) {
    await tick();
    if (!list || !inner) return;
    // The rows' own height (the list itself is stretched to the window), plus the panel's padding.
    const h = Math.ceil(list.offsetTop + inner.offsetHeight + (foot?.offsetHeight ?? 0) + 8);
    if (force || h !== lastHeight) {
      lastHeight = h;
      send('cmd.size', { h: String(h) });
    }
    fades();
  }

  // Fade the edge of the list that has more rows past it, only while it overflows.
  function fades() {
    if (!list) return;
    fadeTop = list.scrollTop > 2;
    fadeBottom = list.scrollTop + list.clientHeight < list.scrollHeight - 3;
  }

  // The window is resized by Rust after the height is sent: look again when the list changes size.
  $effect(() => {
    if (!list || !inner) return;
    const ro = new ResizeObserver(fades);
    ro.observe(list);
    ro.observe(inner);
    return () => ro.disconnect();
  });

  $effect(() => {
    void rows;
    if (shown) reportHeight();
  });

  async function opened(d: { mode: string; prefill: string; pinned: boolean; canFav: boolean; favInBar: boolean; engine: string }) {
    mode = d.mode === 'here' ? 'here' : 'new';
    prefill = d.prefill;
    pinned = d.pinned;
    canFav = d.canFav;
    favInBar = d.favInBar;
    engine = d.engine;
    query = d.prefill;
    history = [];
    boxHits = [];
    sel = firstRow();
    seq += 1;
    shown = true;
    armed = false;
    await tick();
    input?.focus();
    input?.select();
    // Opened again while it was already open: the window has the focus and no focus event will
    // come, so arm now; a first open is armed by the focus event when the window is shown.
    armed = document.hasFocus();
    if (list) list.scrollTop = 0;
    // Rust shows the window when it has this (first height of this open).
    await reportHeight(true);
    // Debug marks for the speed check: the bar has rendered and has the keyboard.
    requestAnimationFrame(() => {
      marks.__cmdOpenedAt = stamp();
      marks.__cmdFocused = document.activeElement === input;
    });
  }

  function closed() {
    shown = false;
    query = '';
    history = [];
    predicted = '';
  }

  onMount(() => {
    const offs = [
      on('cmd.open', (d) => void opened(d)),
      on('cmd.closed', closed),
      on('settings.changed', (d) => {
        favInBar = d.favInBar;
        engine = d.engines.find((e) => e.id === d.search)?.name ?? engine;
      }),
      on('favs.list', (d) => (favs = d.favs)),
      on('box.changed', (d) => (recent = d.recent)),
      on('cmd.box', (d) => {
        if (d.seq === seq && typing) {
          boxHits = d.items;
          requestAnimationFrame(() => (marks.__cmdBoxPaintedAt = stamp()));
        }
      }),
      on('tabs.list', (d) => {
        tabs = d.tabs;
        activeTab = d.active;
        spaces = d.spaces;
        space = d.space;
      }),
      on('cmd.results', (d) => {
        const shown = d.seq === seq && typing;
        ((marks.__cmdLog ??= []) as unknown[]).push({ seq: d.seq, now: seq, shown });
        if (!shown) return;
        history = d.history;
        requestAnimationFrame(() => (marks.__cmdPaintedAt = stamp()));
      })
    ];
    send('cmd.ready');
    return () => offs.forEach((off) => off());
  });
</script>

<svelte:window
  onfocus={() => (armed = true)}
  onblur={() => {
    // Focus went elsewhere (a click on the page): close without taking the keyboard back.
    if (armed && shown) shut(false);
  }}
/>

<div class="cmd" role="dialog" aria-label="Command bar" aria-modal="false">
  <div class="cmd__field">
    <!-- A new tab is Rimba's own start: its mark; Ctrl+L on a page keeps the search glyph. -->
    {#if mode === 'new'}<RimbaMark size={20} />{:else}<Search size={20} strokeWidth={1.6} />{/if}
    <input
      bind:this={input}
      bind:value={query}
      class="cmd__in"
      role="combobox"
      aria-expanded="true"
      aria-controls="cmd-list"
      aria-activedescendant={rows[sel] ? `cmd-${rows[sel].key}` : undefined}
      aria-label={mode === 'new' ? 'Open in a new tab' : 'Go to an address or search'}
      placeholder="Search or enter address"
      spellcheck="false"
      autocomplete="off"
      oninput={ask}
      onkeydown={onKey}
    />
    <kbd class="cmd__esc">Esc</kbd>
  </div>
  <div
    bind:this={list}
    id="cmd-list"
    class="cmd__list"
    class:fade-top={fadeTop}
    class:fade-bottom={fadeBottom}
    role="listbox"
    tabindex="-1"
    onscroll={fades}
    onmousedown={(e) => e.preventDefault()}
  >
    <div bind:this={inner} class="cmd__rows">
    {#each rows as r, i (r.key)}
      {#if r.tile}
        {#if !rows[i - 1]?.tile}
          <div class="cmd__group" role="presentation">Favorites</div>
          <div class="cmd__favs" role="presentation">
            {#each rows as t, j (t.key)}
              {#if t.tile}{@render tile(t, j)}{/if}
            {/each}
          </div>
        {/if}
      {:else if r.kind !== 'search'}
        {@render item(r, i)}
      {/if}
    {/each}
    {#if rows.length === 0}
      <div class="cmd__empty" role="presentation">No matches</div>
    {/if}
    </div>
  </div>
  <!-- "Search the web" is always the last row and stays in view: it is not part of the scrolling list. -->
  {#if rows.length && rows[rows.length - 1].kind === 'search'}
    <div bind:this={foot} class="cmd__foot" role="presentation">
      {@render item(rows[rows.length - 1], rows.length - 1)}
    </div>
  {:else}
    <div bind:this={foot} hidden></div>
  {/if}
</div>
<Tooltip />

{#snippet tile(r: Row, i: number)}
  <div
    id={`cmd-${r.key}`}
    class="cmd__row cmd__fav"
    data-kind="fav"
    data-tile="1"
    role="option"
    aria-selected={i === sel}
    aria-label={r.title}
    title={r.title}
    tabindex="-1"
    onmousemove={() => { if (sel !== i) sel = i; }}
    onclick={() => choose(i)}
    onkeydown={() => {}}
  >
    {#if r.favicon}
      <img src={r.favicon} alt="" width="22" height="22" />
    {:else}
      <span class="cmd__mark" style:--c={glyphColor(r.url ?? '')}><Globe size={20} strokeWidth={1.8} /></span>
    {/if}
  </div>
{/snippet}

{#snippet item(r: Row, i: number)}
  {#if r.group && rows[i - 1]?.group !== r.group}
    <div class="cmd__group" role="presentation">{r.group}</div>
  {/if}
  <div
    id={`cmd-${r.key}`}
    class="cmd__row"
    data-kind={r.kind}
    role="option"
    aria-selected={i === sel}
    tabindex="-1"
    onmousemove={() => { if (sel !== i) sel = i; }}
    onclick={() => choose(i)}
    onkeydown={() => {}}
  >
    <span class="cmd__ic">
      {#if r.favicon}
        <img src={r.favicon} alt="" />
      {:else if r.icon}
        <r.icon size={18} strokeWidth={1.6} />
      {/if}
    </span>
    <span class="cmd__t">{#each lit(r, r.title) as p}{#if p.mark}<mark>{p.t}</mark>{:else}{p.t}{/if}{/each}</span>
    {#if r.meta}
      <span class="cmd__m" class:cmd__m--key={r.kind === 'action'}>{#each (r.kind === 'action' ? [{ t: r.meta, mark: false }] : lit(r, r.meta)) as p}{#if p.mark}<mark>{p.t}</mark>{:else}{p.t}{/if}{/each}</span>
    {/if}
  </div>
{/snippet}

<style>
  /* An overlay view paints solid (CEF Views cannot make it see-through), so the bar is one
     solid panel that fills its window: `--glass-strong` over the desk colour, a hairline and a
     top highlight inside the edge. The window is as tall as the content (Rust sets it). */
  :global(html), :global(body) { background: var(--sidebar-solid); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  .cmd {
    position: absolute;
    border-radius: 16px;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    display: flex;
    flex-direction: column;
    padding: var(--s-2);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
  }
  :global(html.glass) .cmd { box-shadow: var(--sh-float), inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line); }
  /* Off-screen the window keeps its greatest height while open: the panel is as tall as its
     content (Rust cuts the window to it), and opaque (no page behind it shows through). */
  :global(html.osr) .cmd { bottom: auto; max-height: calc(100% - var(--pm-t, 0px) - var(--pm-b, 0px)); box-sizing: border-box; background: var(--bar-solid); }
  .cmd__field {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    flex-shrink: 0;
    min-height: 52px;
    padding-inline: var(--s-3) var(--s-2);
    border-bottom: 1px solid var(--line);
    margin-bottom: var(--s-2);
    color: var(--ink-3);
  }
  .cmd__in {
    flex: 1;
    min-width: 0;
    height: 44px;
    border: 0;
    background: none;
    outline: none;
    font-size: 1.0625rem;
    color: var(--ink);
    user-select: text;
    -webkit-user-select: text;
  }
  .cmd__in::placeholder { color: var(--ink-3); }
  .cmd__in::selection { background: var(--selection); }
  .cmd__esc {
    font-family: var(--font-ui);
    font-size: var(--text-meta);
    color: var(--ink-2);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 2px 6px;
  }
  .cmd__list {
    flex: 1 1 auto;
    min-height: 0;
    position: relative;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .cmd__foot { flex-shrink: 0; padding-top: 2px; border-top: 1px solid var(--line); margin-top: 2px; }
  .cmd__rows { display: flex; flex-direction: column; gap: 2px; }
  .cmd__list.fade-top { -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) 100%); mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) 100%); }
  .cmd__list.fade-bottom { -webkit-mask-image: linear-gradient(to bottom, var(--mask-ink) 0, var(--mask-ink) calc(100% - 24px), transparent 100%); mask-image: linear-gradient(to bottom, var(--mask-ink) 0, var(--mask-ink) calc(100% - 24px), transparent 100%); }
  .cmd__list.fade-top.fade-bottom { -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) calc(100% - 24px), transparent 100%); mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) calc(100% - 24px), transparent 100%); }
  .cmd__group {
    flex-shrink: 0;
    font-size: var(--text-label);
    color: var(--ink-2);
    padding: var(--s-2) var(--s-3) var(--s-1);
  }
  .cmd__row {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: var(--s-3);
    min-height: 44px;
    padding-inline: var(--s-3);
    border-radius: var(--r-control);
    cursor: pointer;
    min-width: 0;
  }
  .cmd__row[aria-selected='true'] { background: var(--chip); box-shadow: var(--sh-small); }
  .cmd__favs { display: flex; flex-wrap: wrap; gap: var(--s-2); padding: var(--s-1) var(--s-3) var(--s-2); }
  .cmd__fav { width: 52px; height: 52px; min-height: 0; padding: 0; justify-content: center; background: var(--well); }
  .cmd__fav img { width: 22px; height: 22px; border-radius: 5px; object-fit: contain; }
  .cmd__mark { display: grid; place-items: center; color: var(--c); }
  .cmd__ic { display: inline-flex; width: 18px; height: 18px; flex-shrink: 0; align-items: center; justify-content: center; color: var(--ink-3); }
  .cmd__ic img { width: 18px; height: 18px; border-radius: 4px; object-fit: cover; }
  .cmd__t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--ink); }
  .cmd__m { font-size: var(--text-label); color: var(--ink-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 40%; }
  .cmd__m--key { font-variant-numeric: tabular-nums; }
  .cmd__empty { padding: var(--s-5) var(--s-3); color: var(--ink-2); }
  mark { background: none; color: inherit; font-weight: var(--w-bold); }
</style>
