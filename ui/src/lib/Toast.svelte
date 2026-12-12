<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { on, send } from './bridge';

  // The toast window (DESIGN.md "Toast"): one line and, when something can be undone, Undo.
  // Rust shows and hides the window and times it out (6 s with Undo); this page fills it. The
  // window is solid `--toast-bg` unless it is drawn off-screen (see below), so only the content
  // moves: it rises and fades in.
  let text = $state('');
  let undo = $state(false);
  let label = $state('Undo');
  let shown = $state(false);
  let box: HTMLElement | undefined = $state();

  // Drawn off-screen into a window of Rimba's own (`?osr`): the page is see-through outside the
  // pill, and Rust sets `glass` and the shadow margins (--pm-*) when a compositor is running.
  if (location.search.includes('osr')) document.documentElement.classList.add('osr');

  // The window is as wide as the toast's text and Undo: say how wide that is (Rust sizes it).
  async function report() {
    await tick();
    if (!box) return;
    const w = Math.ceil(box.scrollWidth) + 20;
    send('toast.size', { w: String(w) });
  }

  onMount(() => {
    const offs = [
      on('toast.show', (d) => {
        text = d.text;
        undo = d.undo;
        label = d.label ?? 'Undo';
        report();
        // A toast replacing another one starts its motion again.
        shown = false;
        requestAnimationFrame(() => requestAnimationFrame(() => (shown = true)));
      }),
      on('toast.hide', () => (shown = false))
    ];
    return () => offs.forEach((off) => off());
  });
</script>

<div class="toast" class:is-on={shown} role="status" aria-live="polite">
  <div class="toast__in" bind:this={box}>
    <span class="toast__t">{text}</span>
    {#if undo}
      <button class="toast__undo" onclick={() => send('toast.undo')}>{label}</button>
    {/if}
  </div>
</div>

<style>
  :global(html), :global(body) { background: var(--toast-bg); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  .toast {
    position: absolute;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    display: flex;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-1) var(--s-1) var(--s-1) var(--s-4);
    border-radius: var(--r-pill);
    background: var(--toast-bg);
    color: var(--toast-ink);
    opacity: 0;
    transform: translateY(100%);
    transition: transform var(--t-toast) var(--ease-out), opacity var(--t-toast) var(--ease-out);
  }
  .toast.is-on { opacity: 1; transform: none; }
  :global(html.glass) .toast { box-shadow: var(--sh-float); }
  .toast__in { display: flex; align-items: center; gap: var(--s-2); height: 100%; width: max-content; }
  .toast__t { flex: 1; min-width: 0; white-space: nowrap; }
  .toast__undo {
    min-height: var(--target);
    padding-inline: var(--s-4);
    border-radius: var(--r-pill);
    color: var(--toast-act);
    font-weight: var(--w-bold);
  }
  .toast__undo:hover { text-decoration: underline; text-underline-offset: 3px; }
  .toast__undo:active { transform: scale(0.97); transition: transform var(--t-press) var(--ease-out); }
  @media (prefers-reduced-motion: reduce) {
    .toast { transform: none; transition: opacity 160ms var(--ease-out); }
    .toast__undo:active { transform: none; }
  }
</style>
