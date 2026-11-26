<script lang="ts">
  import { onMount } from 'svelte';
  import Inbox from '@lucide/svelte/icons/inbox';
  import { on, send } from './bridge';
  import type { HintShow } from './messages';

  // The Save hint (DESIGN.md "Right-edge Save"): a quiet tab at the right edge of the page, level
  // with the pointer, shown while a picture or a link is hovered. Rust owns the window and what
  // it saves; this page only says "Save" and reports the click, and whether the pointer is on it.
  // It never takes the keyboard: it is not focusable.
  let kind = $state<HintShow['kind']>('link');
  let shown = $state(false);

  // Drawn off-screen into a window of Rimba's own (`?osr`): see-through outside the tab, and a
  // shadow when a compositor runs (Rust sets `glass` and the margins --pm-*). That window shows no
  // native tooltip, so the label alone says what it does.
  const osr = location.search.includes('osr');
  if (osr) document.documentElement.classList.add('osr');

  const label = $derived(kind === 'image' ? 'Save this image' : kind === 'link' ? 'Save this link' : 'Save this page');

  onMount(() => {
    const off = on('hint.show', (d) => {
      kind = d.kind as HintShow['kind'];
      // A hint shown again for something else starts its motion again.
      shown = false;
      requestAnimationFrame(() => requestAnimationFrame(() => (shown = true)));
    });
    send('hint.ready');
    return off;
  });
</script>

<button
  class="hint"
  class:is-on={shown}
  tabindex="-1"
  aria-label={label}
  title={osr ? undefined : `${label} (Ctrl+D saves the page)`}
  onmouseenter={() => send('hint.hold')}
  onmouseleave={() => send('hint.leave')}
  onclick={() => send('hint.save')}
>
  <Inbox size={22} strokeWidth={1.5} />
  <span class="hint__t">Save</span>
</button>

<style>
  /* Opaque like the other overlays: the window is the tab, so only its content moves. */
  :global(html), :global(body) { background: var(--glass-strong); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  .hint {
    position: absolute;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--s-1);
    background: var(--glass-strong);
    border-radius: 16px 0 0 16px;
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    color: var(--ink-2);
    font-size: var(--text-meta);
    opacity: 0;
    transform: translateX(8px);
    transition: opacity var(--t-hover) var(--ease-out), transform var(--t-zone) var(--ease-out), color var(--t-hover) var(--ease-out);
  }
  .hint.is-on { opacity: 1; transform: none; }
  :global(html.glass) .hint { box-shadow: var(--sh-float), inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line); }
  .hint:hover { color: var(--ink); }
  .hint:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  @media (prefers-reduced-motion: reduce) {
    .hint, .hint.is-on { transform: none; transition: opacity 160ms var(--ease-out); }
    .hint:active { transform: none; }
  }
</style>
