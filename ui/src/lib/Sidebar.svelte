<script lang="ts">
  import { onMount, tick } from 'svelte';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import X from '@lucide/svelte/icons/x';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Lock from '@lucide/svelte/icons/lock';
  import LockOpen from '@lucide/svelte/icons/lock-open';
  import Puzzle from '@lucide/svelte/icons/puzzle';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import { on, send, log } from './bridge';

  // The sidebar is hidden until the pointer reaches the left edge (a 6 px hotspot view)
  // or Ctrl+S pins it. Rust owns the view's size; this component owns the animation.
  const GRACE_MS = 280;

  let open = $state(false);
  let pinned = $state(false);
  let sidebarWidth = $state(280);
  let url = $state('');
  let title = $state('');
  let loading = $state(false);
  let canBack = $state(false);
  let canForward = $state(false);
  let blocked = $state(0);
  let toast = $state('');
  let editing = $state(false);
  let draft = $state('');
  let input: HTMLInputElement | undefined = $state();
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
    const edge = e.clientX <= 0 || e.clientY <= 0 || e.clientX >= window.innerWidth - 1 || e.clientY >= window.innerHeight - 1;
    if (edge || e.clientX < 0) scheduleHide();
  }

  function scheduleHide() {
    if (pinned || editing) return;
    clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => {
      open = false;
      send('sidebar.collapse');
    }, GRACE_MS);
  }

  // Empty parts of the sidebar move the window; double-click maximises. Overlay views do not
  // get drag regions, so pointer moves are sent to Rust, which moves the window.
  let dragging = false;
  function dragStart(e: PointerEvent) {
    if (e.button !== 0 || e.detail > 1) return;
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    send('window.drag', { x: String(e.screenX), y: String(e.screenY) });
  }
  function dragMove(e: PointerEvent) {
    if (dragging) send('window.dragmove', { x: String(e.screenX), y: String(e.screenY) });
  }
  function dragEnd() {
    if (!dragging) return;
    dragging = false;
    send('window.dragend');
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

  async function startEdit() {
    editing = true;
    draft = url;
    await tick();
    input?.focus();
    input?.select();
  }

  // While the address is being edited Rust must not collapse the sidebar under the cursor.
  $effect(() => {
    send('sidebar.hold', { on: editing ? '1' : '0' });
  });

  function submit() {
    editing = false;
    if (draft.trim()) send('nav.go', { url: draft.trim() });
  }

  function cancel() {
    editing = false;
  }

  function showToast(text: string) {
    toast = text;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ''), 3000);
  }

  onMount(() => {
    const offs = [
      on('layout', (d) => {
        sidebarWidth = d.sidebarWidth;
        if (d.pinned !== pinned) setPinned(d.pinned);
      }),
      on('page.url', (d) => (url = d.url)),
      on('page.title', (d) => (title = d.title)),
      on('page.loading', (d) => {
        loading = d.loading;
        canBack = d.back;
        canForward = d.forward;
      }),
      on('adblock.count', (d) => (blocked = d.blocked)),
      on('toast', (d) => showToast(d.text)),
    ];
    send('sidebar.ready');
    return () => offs.forEach((off) => off());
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
  class:is-loading={loading}
  style:--side-w="{sidebarWidth}px"
  aria-label="Browser"
  onmouseenter={() => clearTimeout(leaveTimer)}
>
  <div class="side__nav">
    <button class="ib" aria-label="Back" title="Back (Alt+Left)" disabled={!canBack} onclick={() => send('nav.back')}>
      <ChevronLeft size={20} strokeWidth={1.8} />
    </button>
    <button class="ib" aria-label="Forward" title="Forward (Alt+Right)" disabled={!canForward} onclick={() => send('nav.forward')}>
      <ChevronRight size={20} strokeWidth={1.8} />
    </button>
    <button
      class="ib"
      aria-label={loading ? 'Stop' : 'Reload'}
      title={loading ? 'Stop' : 'Reload (F5)'}
      onclick={() => send(loading ? 'nav.stop' : 'nav.reload')}
    >
      {#if loading}<X size={20} strokeWidth={1.8} />{:else}<RotateCw size={20} strokeWidth={1.8} />{/if}
    </button>
    <span class="side__grow drag" aria-hidden="true" onpointerdown={dragStart} onpointermove={dragMove} onpointerup={dragEnd} onpointercancel={dragEnd} ondblclick={() => send('window.max')}></span>
    <div class="wcs" role="group" aria-label="Window">
      <button class="wc" aria-label="Minimise" title="Minimise" onclick={() => send('window.min')}>
        <ChevronDown size={16} strokeWidth={2.25} />
      </button>
      <button class="wc" aria-label="Maximise" title="Maximise (double-click the empty top row)" onclick={() => send('window.max')}>
        <ChevronUp size={16} strokeWidth={2.25} />
      </button>
      <button class="wc wc--close" aria-label="Close window" title="Close" onclick={() => send('window.close')}>
        <X size={16} strokeWidth={2.25} />
      </button>
    </div>
  </div>

  {#if editing}
    <input
      bind:this={input}
      bind:value={draft}
      class="addr addr--edit"
      aria-label="Address"
      spellcheck="false"
      onkeydown={(e) => {
        if (e.key === 'Enter') submit();
        else if (e.key === 'Escape') cancel();
      }}
      onblur={cancel}
    />
  {:else}
    <button class="addr" title="Edit address (Ctrl+L)" aria-label={`Address: ${url}`} onclick={startEdit}>
      <span class="gl">{#if parts.secure}<Lock size={16} strokeWidth={1.8} />{:else}<LockOpen size={16} strokeWidth={1.8} />{/if}</span>
      <span class="addr__host">{parts.host}</span>
      <span class="addr__path">{parts.path}</span>
    </button>
  {/if}

  <div class="side__fill drag" aria-hidden="true" onpointerdown={dragStart} onpointermove={dragMove} onpointerup={dragEnd} onpointercancel={dragEnd} ondblclick={() => send('window.max')}></div>

  <!-- Phase 1 test controls. They give way to Settings in phase 6. -->
  <div class="side__foot">
    <span class="foot-meta" title="Requests blocked by the built-in blocker"><ShieldCheck size={16} strokeWidth={1.8} /> <span class="num">{blocked}</span> blocked</span>
    <button class="ib ib--sm" aria-label="Extensions" title="Extensions" onclick={() => send('ext.popup')}>
      <Puzzle size={18} strokeWidth={1.8} />
    </button>
  </div>

  {#if toast}<div class="toast" role="status">{toast}</div>{/if}
</aside>

<style>
  /* The overlay view cannot be transparent (CEF Views paints it opaque), so the panel is a
     solid soft-green surface (DESIGN.md: "solid soft-green surface, no blur or see-through")
     that fills the view; Rust slides the view itself. */
  :global(html), :global(body) { background: var(--desk); }
  .side {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s-3);
    padding: var(--s-2) var(--s-2) var(--s-2) var(--s-2);
    padding-right: calc(var(--s-2) + 6px);
    background: var(--sidebar-solid);
    box-shadow: inset -1px 0 0 var(--glass-line);
    overflow: hidden;
  }
  .side > :global(*) { position: relative; }

  .side__nav { display: flex; align-items: center; }
  .side__grow { flex: 1; align-self: stretch; }
  .side__fill { flex: 1; }
  .wcs { display: flex; gap: 2px; margin-inline-end: var(--s-1); }

  .ib {
    width: var(--target);
    height: var(--target);
    display: grid;
    place-items: center;
    border-radius: var(--r-control);
    color: var(--ink-2);
  }
  .wc {
    width: 28px;
    height: 28px;
    border-radius: var(--r-pill);
    display: grid;
    place-items: center;
    color: var(--ink-3);
  }
  .wc:hover { background: var(--wc-hover); transition: background-color var(--t-hover) var(--ease-out); }
  .wc--close:hover { background: var(--wc-close); color: var(--on-wc-close); }
  .ib:disabled { color: var(--ink-3); opacity: 0.5; cursor: default; }
  .ib:active:not(:disabled), .wc:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .ib:not(:disabled):hover {
    background: var(--well);
    color: var(--ink);
    transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out);
  }
  .ib--sm { width: 32px; height: 32px; border-radius: var(--r-thumb); }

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
  .addr:hover { background: var(--well-2); transition: background-color var(--t-hover) var(--ease-out); }
  .addr--edit { border: 0; outline: 2px solid var(--focus); outline-offset: -2px; user-select: text; -webkit-user-select: text; width: 100%; }
  .addr__host { font-weight: var(--w-bold); color: var(--ink); overflow: hidden; text-overflow: ellipsis; flex-shrink: 1; min-width: 0; }
  .addr__path { color: var(--ink-2); overflow: hidden; text-overflow: ellipsis; min-width: 0; flex: 1; }
  .gl { color: var(--ink-3); display: inline-flex; }

  .side__foot { display: flex; align-items: center; justify-content: space-between; min-height: 36px; padding-inline: var(--s-2); color: var(--ink-3); font-size: var(--text-label); }
  .foot-meta { display: inline-flex; align-items: center; gap: 6px; }
  .num { font-variant-numeric: tabular-nums; }

  .toast {
    position: absolute;
    left: var(--s-3);
    right: var(--s-3);
    bottom: 48px;
    padding: var(--s-2) var(--s-3);
    border-radius: var(--r-control);
    background: var(--toast-bg);
    color: var(--toast-ink, var(--ink));
    font-size: var(--text-label);
  }

</style>
