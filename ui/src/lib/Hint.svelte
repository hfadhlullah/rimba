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
  title="{label} (Ctrl+D saves the page)"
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
  .hint {
    position: absolute;
    inset: 0;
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
  .hint:hover { color: var(--ink); }
  .hint:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  @media (prefers-reduced-motion: reduce) {
    .hint, .hint.is-on { transform: none; transition: opacity 160ms var(--ease-out); }
    .hint:active { transform: none; }
  }
</style>
