<script lang="ts">
  /** Rimba Vault is loaded: its key button shows in the address pill. */
  let vault = $state(false);
  /** Rimba Vault is signed in and locked: its key shows a padlock. */
  let vaultLocked = $state(false);
  import { onMount, tick } from 'svelte';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import X from '@lucide/svelte/icons/x';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Lock from '@lucide/svelte/icons/lock';
  import LockOpen from '@lucide/svelte/icons/lock-open';
  import KeyRound from '@lucide/svelte/icons/key-round';
  import SettingsIcon from '@lucide/svelte/icons/settings';
  import Search from '@lucide/svelte/icons/search';
  import PanelLeft from '@lucide/svelte/icons/panel-left';
  import Tabs from './Tabs.svelte';
  import Tooltip from './Tooltip.svelte';
  import Favorites from './Favorites.svelte';
  import Spaces from './Spaces.svelte';
  import Shelf from './Shelf.svelte';
  import { on, send } from './bridge';
  import type { FavInfo, SpaceInfo, TabInfo, TabGroup } from './messages';

  // The sidebar is hidden until the pointer reaches the left edge (a 6 px hotspot view)
  // or Ctrl+S pins it. Rust owns the view's size; this component owns the animation.
  const GRACE_MS = 280;

  let open = $state(false);
  let pinned = $state(false);
  // Pinned beside the page card: the sidebar sits flat on the window colour, with no panel of its own.
  let flat = $state(false);
  let sidebarWidth = $state(280);
  let url = $state('');
  let title = $state('');
  let loading = $state(false);
  let canBack = $state(false);
  let canForward = $state(false);
  let toast = $state('');
  let toastAction = $state<number | null>(null);
  let tabs = $state<TabInfo[]>([]);
  let groups = $state<TabGroup[]>([]);
  let activeTab = $state<number | null>(null);
  let favs = $state<FavInfo[]>([]);
  let spaces = $state<SpaceInfo[]>([]);
  let space = $state(0);
  // The lists hold every space's; the sidebar shows one.
  const tabsHere = $derived(tabs.filter((t) => t.space === space));
  const favsHere = $derived(favs.filter((f) => f.space === space));
  let grid: ReturnType<typeof Favorites> | undefined = $state();
  let finding = $state(false);
  let findText = $state('');
  let findCount = $state({ count: 0, active: 0 });
  let findInput: HTMLInputElement | undefined = $state();
  let side: HTMLElement | undefined = $state();

  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  const parts = $derived.by(() => {
    try {
      const u = new URL(url);
      const host = u.host.replace(/^www\./, '');
      const path = (u.pathname === '/' ? '' : u.pathname) + u.search;
      return { host, path, secure: u.protocol === 'https:' };
    } catch {
      return { host: url, path: '', secure: false };
    }
  });

  function reveal(startedAt: number) {
    clearTimeout(leaveTimer);
    if (open) return;
    open = true;
    // Epoch time of the pointer event, so Rust can time arrival to fully shown.
    send('sidebar.expand', { ts: String(performance.timeOrigin + startedAt) });
  }

  // Resizing the overlay makes the engine send a synthetic mouseleave from inside the view.
  // Only a leave at an edge of the view counts.
  function onLeave(e: MouseEvent) {
    // Leaving to the left is the gap between the panel and the window edge (the hotspot is in it): Rust
    // closes the panel after the pointer has been away from it and that gap for a moment.
    // (the panel's own box: off-screen, the window also holds a shadow margin around it)
    const r = side?.getBoundingClientRect();
    const edge = r
      ? e.clientY <= r.top || e.clientX >= r.right - 1 || e.clientY >= r.bottom - 1
      : e.clientY <= 0 || e.clientX >= window.innerWidth - 1 || e.clientY >= window.innerHeight - 1;
    if (edge) scheduleHide();
  }

  function scheduleHide() {
    if (pinned) return;
    clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => {
      open = false;
      send('sidebar.collapse');
    }, GRACE_MS);
  }

  // The empty parts of the top row move the window (frameless): once the pointer has moved a
  // few pixels with the button down, the window manager takes over the move.
  let press: { x: number; y: number } | null = null;
  // An empty spot of the sidebar: not a control, a tab, a favorite, the address or the Shelf.
  const emptySpot = (t: EventTarget | null) =>
    t instanceof HTMLElement && !t.closest('button, input, a, [data-tab], [data-fav], [role="button"], .url, .find, .shelf, .tabs');
  function dragStart(e: PointerEvent) {
    if (e.button !== 0 || !emptySpot(e.target)) return;
    press = { x: e.screenX, y: e.screenY };
  }
  function dragMove(e: PointerEvent) {
    if (!press) return;
    if (Math.abs(e.screenX - press.x) + Math.abs(e.screenY - press.y) > 3) {
      press = null;
      send('window.move');
    }
  }
  function dragEnd() {
    press = null;
  }

  function setPinned(on: boolean) {
    pinned = on;
    if (on) {
      clearTimeout(leaveTimer);
      open = true;
    } else {
      scheduleHide();
    }
  }

  // While the find box is being edited, or the downloads popup is open, Rust must not collapse
  // the sidebar under the cursor. `sidebar.hold` is one flag: only this file sends it.
  let dlHold = $state(false);
  $effect(() => {
    send('sidebar.hold', { on: finding || dlHold ? '1' : '0' });
  });

  async function openFind() {
    finding = true;
    findCount = { count: 0, active: 0 };
    await tick();
    findInput?.focus();
    findInput?.select();
    if (findText) send('find.start', { text: findText });
  }

  function closeFind() {
    finding = false;
    send('find.stop');
  }

  function showToast(text: string, action: number | null = null) {
    toast = text;
    toastAction = action;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ''), action === null ? 3000 : 6000);
  }

  // Rust needs to know which
  // theme "system" resolves to.
  function reportDark() {
    const t = document.documentElement.dataset.theme;
    const dark = t ? t === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
    send('ui.dark', { on: dark ? '1' : '0' });
  }

  onMount(() => {
    const offs = [
      on('layout', (d) => {
        sidebarWidth = d.sidebarWidth;
        if (d.pinned !== pinned) setPinned(d.pinned);
        flat = d.flat;
      }),
      on('slide', (d) => document.documentElement.style.setProperty('--slide-x', `${d.x}px`)),
      on('page.url', (d) => (url = d.url)),
      on('page.title', (d) => (title = d.title)),
      on('page.loading', (d) => {
        loading = d.loading;
        canBack = d.back;
        canForward = d.forward;
      }),
      on('tabs.list', (d) => {
        tabs = d.tabs;
        groups = d.groups;
        activeTab = d.active;
        spaces = d.spaces;
        space = d.space;
      }),
      on('favs.list', (d) => (favs = d.favs)),
      on('find.open', openFind),
      on('find.result', (d) => (findCount = d)),
      on('settings.changed', (d) => {
        vault = d.vault;
        queueMicrotask(reportDark);
      }),
      on('vault.lock', (d) => (vaultLocked = d.locked)),
      on('toast', (d) => showToast(d.text, d.actionId)),
    ];
    const mq = matchMedia('(prefers-color-scheme: dark)');
    mq.addEventListener('change', reportDark);
    reportDark();
    send('sidebar.ready');
    return () => {
      offs.forEach((off) => off());
      mq.removeEventListener('change', reportDark);
    };
  });
</script>

<svelte:document
  onmouseenter={(e) => reveal(e.timeStamp)}
  onmouseleave={onLeave}
  onmouseover={(e) => reveal(e.timeStamp)}
/>

<aside
  bind:this={side}
  class="side"
  class:is-flat={flat}
  class:is-loading={loading}
  style:--side-w="{sidebarWidth}px"
  aria-label="Browser"
  onmouseenter={() => clearTimeout(leaveTimer)}
  onpointerdown={dragStart}
  onpointermove={dragMove}
  onpointerup={dragEnd}
  onpointercancel={dragEnd}
  ondblclick={(e) => { if (emptySpot(e.target)) send('window.max'); }}
>
  <div class="side__nav" role="toolbar" aria-label="Window and navigation">
    <div class="wcs" role="group" aria-label="Window">
      <button class="wc wc--close" aria-label="Close window" title="Close" onclick={() => send('window.close')}><svg viewBox="0 0 8 8" aria-hidden="true"><path d="M1.6 1.6l4.8 4.8M6.4 1.6L1.6 6.4" /></svg></button>
      <button class="wc wc--min" aria-label="Minimise" title="Minimise" onclick={() => send('window.min')}><svg viewBox="0 0 8 8" aria-hidden="true"><path d="M1.4 4h5.2" /></svg></button>
      <button class="wc wc--max" aria-label="Maximise" title="Maximise (double-click the top row)" onclick={() => send('window.max')}><svg viewBox="0 0 8 8" aria-hidden="true"><path class="fill" d="M2 2h3.2L2 5.2zM6 6H2.8L6 2.8z" /></svg></button>
    </div>
    <button class="ib" data-anim="panel" aria-label={pinned ? 'Unpin sidebar' : 'Pin sidebar'} title={pinned ? 'Unpin sidebar (Ctrl+S)' : 'Pin sidebar (Ctrl+S)'} aria-pressed={pinned} onclick={() => send('sidebar.pin', { on: pinned ? '0' : '1' })}>
      <PanelLeft size={18} strokeWidth={1.8} />
    </button>
    <span class="side__grow" aria-hidden="true"></span>
    <button class="ib" data-anim="back" aria-label="Back" title="Back (Alt+Left)" disabled={!canBack} onclick={() => send('nav.back')}>
      <ChevronLeft size={20} strokeWidth={1.8} />
    </button>
    <button class="ib" data-anim="forward" aria-label="Forward" title="Forward (Alt+Right)" disabled={!canForward} onclick={() => send('nav.forward')}>
      <ChevronRight size={20} strokeWidth={1.8} />
    </button>
    <button
      class="ib"
      data-anim={loading ? 'close' : 'reload'}
      aria-label={loading ? 'Stop' : 'Reload'}
      title={loading ? 'Stop' : 'Reload (F5)'}
      onclick={() => send(loading ? 'nav.stop' : 'nav.reload')}
    >
      {#if loading}<X size={20} strokeWidth={1.8} />{:else}<RotateCw size={20} strokeWidth={1.8} />{/if}
    </button>
  </div>

  {#if finding}
    <div class="find" role="search">
      <Search size={16} strokeWidth={1.8} />
      <input
        bind:this={findInput}
        bind:value={findText}
        class="find__in"
        aria-label="Find in page"
        placeholder="Find in page"
        spellcheck="false"
        oninput={() => send('find.start', { text: findText })}
        onkeydown={(e) => {
          if (e.key === 'Enter') send(e.shiftKey ? 'find.prev' : 'find.next');
          else if (e.key === 'Escape') closeFind();
        }}
      />
      <span class="find__n num" aria-live="polite">{findText ? `${findCount.active}/${findCount.count}` : ''}</span>
      <button class="ib ib--sm" aria-label="Previous match" title="Previous (Shift+Enter)" onclick={() => send('find.prev')}><ChevronUp size={16} strokeWidth={1.8} /></button>
      <button class="ib ib--sm" aria-label="Next match" title="Next (Enter)" onclick={() => send('find.next')}><ChevronDown size={16} strokeWidth={1.8} /></button>
      <button class="ib ib--sm" data-anim="close" aria-label="Close find" title="Close (Esc)" onclick={closeFind}><X size={16} strokeWidth={1.8} /></button>
    </div>
  {/if}

  <div class="addrw">
  <button class="addr" class:has-key={vault} title="Go to an address (Ctrl+L)" aria-label={`Address: ${url}`} onclick={() => send('cmd.open', { mode: 'here' })}>
    {#if url}
      <span class="gl">{#if parts.secure}<Lock size={16} strokeWidth={1.8} />{:else}<LockOpen size={16} strokeWidth={1.8} />{/if}</span>
      <span class="addr__host">{parts.host}</span>
      <span class="addr__path">{parts.path}</span>
    {:else}
      <span class="gl"><Search size={16} strokeWidth={1.8} /></span>
      <span class="addr__path">Search or enter address</span>
    {/if}
  </button>
  {#if vault}
    <!-- Rimba Vault (Bitwarden): fill, save or look up a login for the page shown. A small
         padlock on the key while it is locked (`vault.lock`; a plain padlock would read as the
         site's own at the pill's start); a click opens it to unlock. -->
    <button class="addr__key" class:locked={vaultLocked} data-anim="open" aria-label={vaultLocked ? 'Rimba Vault — locked' : 'Rimba Vault'} title={vaultLocked ? 'Rimba Vault — locked' : 'Rimba Vault'} onclick={() => send('ext.popup')}><KeyRound size={16} strokeWidth={1.8} />{#if vaultLocked}<span class="addr__badge" aria-hidden="true"><Lock size={9} strokeWidth={2.6} /></span>{/if}</button>
  {/if}
  </div>

  <!-- The shown space is a folder with its favorites in it, its tab joined to its body; the other
       spaces stand behind it. Edges at rest, names on a hover here. -->
  <div class="cabinet">
    <Spaces {spaces} {space} />
    <div class="folder" class:is-empty={!favsHere.length}><Favorites bind:this={grid} favs={favsHere} {spaces} /></div>
  </div>

  <Tabs tabs={tabsHere} {groups} {spaces} active={activeTab} {grid} />

  <div class="side__fill" aria-hidden="true"></div>

  <Shelf onhold={(on) => (dlHold = on)} />

  {#if toast}
    <div class="toast" role="status">
      <span class="toast__t">{toast}</span>
      {#if toastAction !== null}
        <button class="toast__act" onclick={() => { send('download.show', { id: String(toastAction) }); toast = ''; }}>Show</button>
      {/if}
    </div>
  {/if}
</aside>
<Tooltip />

<style>
  /* The overlay window is the panel: Rust places it 8 px inside the tab window and clips it to
     16 px corners (X11 shape). The slide moves this panel with a transform (`slide` event) while
     the shape keeps the part in view: the window itself never leaves the tab window. The view cannot be transparent (CEF
     Views paints it opaque), so the panel is the solid glass colour with the concept's top
     sheen and 1 px edge; no blur, no soft shadow outside the window. */
  :global(html), :global(body) { background: var(--sidebar-solid); }
  .side {
    position: absolute;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    padding: var(--s-2);
    border-radius: 16px;
    background: linear-gradient(to bottom, var(--glass-sheen), transparent 160px), var(--sidebar-solid);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    overflow: hidden;
    transform: translateX(var(--slide-x, 0px));
  }
  /* Pinned next to the page card (Zen): the content sits right on the window colour. */
  /* Off-screen with a compositor: the edge shadow falls on the page beside the panel. */
  :global(html.glass) .side:not(.is-flat) { box-shadow: var(--sh-edge), var(--sh-float), inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line); }
  .side.is-flat { border-radius: 0; background: var(--sidebar-solid); box-shadow: none; }
  .side > :global(*:not(.ghost, .menu, .menu-scrim, .shelf.is-collapsed, .dl-pop)) { position: relative; }

  .side__nav { display: flex; align-items: center; }
  .side__grow { flex: 1; align-self: stretch; }
  /* Window buttons (frameless, Zen/Arc): three dots, coloured with their glyph on hover. */
  .wcs { display: flex; gap: 8px; padding-inline: 6px 8px; }
  .wc {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--wc-dot, color-mix(in srgb, var(--ink-3) 45%, transparent));
    color: transparent;
    transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out);
  }
  .wc svg { width: 8px; height: 8px; fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; }
  .wc svg .fill { fill: currentColor; stroke: none; }
  /* Each dot takes its colour and glyph on its own hover (or keyboard focus). */
  .wc--close:is(:hover, :focus-visible) { background: #ff5f57; color: rgb(77 0 0 / 0.85); }
  .wc--min:is(:hover, :focus-visible) { background: #febc2e; color: rgb(90 58 0 / 0.85); }
  .wc--max:is(:hover, :focus-visible) { background: #28c840; color: rgb(0 58 0 / 0.85); }
  .wc:active { filter: brightness(0.85); }
  .side__fill { flex: 1; }

  .ib {
    width: var(--target);
    height: var(--target);
    display: grid;
    place-items: center;
    border-radius: var(--r-control);
    color: var(--ink-2);
  }
  .ib:disabled { color: var(--ink-3); opacity: 0.5; cursor: default; }
  .ib:active:not(:disabled) { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .ib:not(:disabled):hover {
    background: var(--well);
    color: var(--ink);
    transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out);
  }
  .ib--sm { width: 32px; height: 32px; border-radius: var(--r-thumb); }

  .cabinet {
    display: flex; flex-direction: column; flex-shrink: 0; min-width: 0;
  }
  .folder { padding: 6px; border: 1px solid var(--line); border-radius: 14px; background: var(--folder); --s-2: 6px; }
  .folder.is-empty:not(:has(:global(.favs))) { padding: 0; height: 10px; border-radius: 5px; }
  .addr {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--target);
    padding-inline: var(--s-3);
    border-radius: var(--r-control);
    background: var(--well);
    text-align: start;
    white-space: nowrap;
    overflow: hidden;
    min-width: 0;
    flex-shrink: 0;
  }
  .addrw { position: relative; display: flex; flex-direction: column; flex-shrink: 0; min-width: 0; }
  .addr.has-key { padding-inline-end: calc(var(--s-3) + 28px); }
  .addr__key {
    position: absolute;
    inset-block: 0;
    right: 6px;
    margin-block: auto;
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border-radius: var(--r-thumb);
    color: var(--ink-3);
  }
  .addr__key:hover { color: var(--ink); background: var(--well); }
  /* The vault is locked: a small padlock on the key's lower right, cut out of the pill. */
  .addr__badge {
    position: absolute;
    right: 4px;
    bottom: 4px;
    display: grid;
    place-items: center;
    padding: 1px;
    border-radius: 3px;
    background: var(--well);
    line-height: 0;
  }
  .addr:hover { background: var(--well-2); transition: background-color var(--t-hover) var(--ease-out); }
  .addr__host { font-weight: var(--w-bold); color: var(--ink); overflow: hidden; text-overflow: ellipsis; flex-shrink: 1; min-width: 0; }
  .addr__path { color: var(--ink-2); overflow: hidden; text-overflow: ellipsis; min-width: 0; flex: 1; }
  .gl { color: var(--ink-3); display: inline-flex; }

  .num { font-variant-numeric: tabular-nums; }

  .find {
    display: flex;
    align-items: center;
    gap: var(--s-1);
    min-height: var(--target);
    padding-inline: var(--s-3) var(--s-1);
    border-radius: var(--r-control);
    background: var(--well);
    color: var(--ink-3);
    flex-shrink: 0;
  }
  .find__in { flex: 1; min-width: 0; border: 0; background: none; outline: none; user-select: text; -webkit-user-select: text; color: var(--ink); }
  .find__in::placeholder { color: var(--ink-3); }
  .find__n { color: var(--ink-3); font-size: var(--text-label); white-space: nowrap; }
  .find:focus-within { outline: 2px solid var(--focus); outline-offset: -2px; }

  .toast {
    position: absolute;
    left: var(--s-3);
    right: var(--s-3);
    bottom: 48px;
    display: flex;
    align-items: center;
    gap: var(--s-3);
    padding: var(--s-2) var(--s-3);
    border-radius: var(--r-control);
    background: var(--toast-bg);
    color: var(--toast-ink, var(--ink));
    font-size: var(--text-label);
  }
  .toast__t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .toast__act { color: var(--toast-act); font-weight: var(--w-bold); }

</style>
