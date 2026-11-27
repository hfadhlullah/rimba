<script lang="ts">
  import { onMount } from 'svelte';
  import { on } from './bridge';

  // A panel drawn off-screen (`?osr`) has no native tooltip window: Rust sends the text CEF wants
  // shown (`tooltip.show`) and this draws it by the pointer, inside the panel.
  let text = $state('');
  let x = $state(0);
  let y = $state(0);

  onMount(() => {
    const move = (e: PointerEvent) => {
      x = e.clientX;
      y = e.clientY;
    };
    addEventListener('pointermove', move, true);
    const offs = [on('tooltip.show', (d) => (text = d.text)), on('tooltip.hide', () => (text = ''))];
    return () => {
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
