<script lang="ts">
  import { onMount } from 'svelte';
  import { on } from './bridge';

  // A panel drawn off-screen (`?osr`) has no native tooltip window: Rust sends the text CEF wants
  // shown (`tooltip.show`) and this draws it by the pointer, inside the panel.
  // Shown only once the pointer has rested on the same spot for REST_MS, like a native tooltip
  // with a long delay; any real move hides it and starts the wait again.
  const REST_MS = 2000;
  let text = $state('');
  let x = $state(0);
  let y = $state(0);
  let pending = '';
  let timer: ReturnType<typeof setTimeout> | undefined;
  let restX = 0;
  let restY = 0;

  function arm() {
    clearTimeout(timer);
    if (!pending) return;
    timer = setTimeout(() => (text = pending), REST_MS);
  }

  onMount(() => {
    const move = (e: PointerEvent) => {
      x = e.clientX;
      y = e.clientY;
      if (Math.abs(x - restX) > 4 || Math.abs(y - restY) > 4) {
        restX = x;
        restY = y;
        text = '';
        arm();
      }
    };
    addEventListener('pointermove', move, true);
    const offs = [
      on('tooltip.show', (d) => {
        if (d.text === pending) return;
        pending = d.text;
        text = '';
        arm();
      }),
      on('tooltip.hide', () => {
        pending = '';
        text = '';
        clearTimeout(timer);
      }),
    ];
    return () => {
      clearTimeout(timer);
      removeEventListener('pointermove', move, true);
      offs.forEach((off) => off());
    };
  });
</script>

{#if text}
  <div
    class="tip"
    role="tooltip"
    style:left="{Math.max(4, Math.min(x + 12, innerWidth - 260))}px"
    style:top="{y + 40 > innerHeight ? y - 36 : y + 22}px"
  >{text}</div>
{/if}

<style>
  .tip {
    position: fixed;
    z-index: 10;
    max-width: 248px;
    padding: 6px 10px;
    border-radius: var(--r-control);
    background: var(--toast-bg);
    color: var(--toast-ink, var(--ink));
    font-size: var(--text-label);
    white-space: pre-line;
    pointer-events: none;
    box-shadow: var(--sh-small);
  }
</style>
