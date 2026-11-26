<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Check from '@lucide/svelte/icons/check';
  import Plus from '@lucide/svelte/icons/plus';

  // A small menu of choices at a point (DESIGN.md "Move picker"): "Move to" a collection, with a
  // "New collection…" row that turns into a name field; also the collection tab's Rename and
  // Delete. Arrow keys move, Enter chooses, Esc leaves (the Box handles it before it leaves
  // itself). Solid glass, `--glass-strong`.
  type Option = { key: string; label: string; checked?: boolean };
  let {
    x,
    y,
    title,
    options,
    allowNew = false,
    onpick,
    onnew,
    onclose
  }: {
    x: number;
    y: number;
    title: string;
    options: Option[];
    allowNew?: boolean;
    onpick: (key: string) => void;
    onnew?: (name: string) => void;
    onclose: () => void;
  } = $props();

  let root: HTMLElement | undefined = $state();
  let naming = $state(false);
  let name = $state('');
  let input: HTMLInputElement | undefined = $state();
  let left = $state(0);
  let top = $state(0);

  const buttons = () => Array.from(root?.querySelectorAll<HTMLButtonElement>('button') ?? []);

  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (naming) {
        naming = false;
        tick().then(() => buttons().at(-1)?.focus());
      } else onclose();
      return;
    }
    if (naming) return;
    const list = buttons();
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === 'ArrowDown' || (e.key === 'Tab' && !e.shiftKey)) {
      e.preventDefault();
      list[(i + 1) % list.length]?.focus();
    } else if (e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey)) {
      e.preventDefault();
      list[(i - 1 + list.length) % list.length]?.focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      list[0]?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      list.at(-1)?.focus();
    }
  }

  async function startNaming() {
    naming = true;
    await tick();
    input?.focus();
  }

  function submit() {
    const n = name.trim();
    if (!n) return;
    onnew?.(n);
  }

  onMount(() => {
    // Keep the menu inside the window.
    const r = root!.getBoundingClientRect();
    left = Math.max(8, Math.min(x, innerWidth - r.width - 8));
    top = Math.max(8, Math.min(y, innerHeight - r.height - 8));
    const first = root!.querySelector<HTMLButtonElement>('[aria-checked="true"]') ?? root!.querySelector<HTMLButtonElement>('button');
    first?.focus();
  });
</script>

<!-- The scrim only catches a click outside the menu; the menu itself is the interactive part. -->
<div class="scrim" role="presentation" onmousedown={onclose} oncontextmenu={(e) => { e.preventDefault(); onclose(); }}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div bind:this={root} class="picker" role="menu" aria-label={title} style:left="{left}px" style:top="{top}px" tabindex="-1" onkeydown={key}>
  <p class="picker__h">{title}</p>
  {#each options as o (o.key)}
    <button role="menuitemradio" aria-checked={o.checked ?? false} data-key={o.key} onclick={() => onpick(o.key)}>
      <span>{o.label}</span>
      {#if o.checked}<Check size={16} strokeWidth={1.8} />{/if}
    </button>
  {/each}
  {#if allowNew}
    {#if naming}
      <form class="picker__new" onsubmit={(e) => { e.preventDefault(); submit(); }}>
        <input bind:this={input} bind:value={name} maxlength="40" placeholder="Name" aria-label="Name of the new collection" spellcheck="false" autocomplete="off" />
      </form>
    {:else}
      <button role="menuitem" data-key="new" onclick={startNaming}>
        <span>New collection…</span>
        <Plus size={16} strokeWidth={1.8} />
      </button>
    {/if}
  {/if}
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 9; }
  .picker {
    position: fixed;
    z-index: 10;
    min-width: 220px;
    max-width: 320px;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    padding: var(--s-1);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line), var(--sh-float);
    display: grid;
    gap: 2px;
    outline: none;
    animation: pickIn var(--t-pick) var(--ease-out) 1;
  }
  @keyframes pickIn { from { opacity: 0; transform: translateY(-4px) scale(0.98); } to { opacity: 1; transform: none; } }
  .picker__h { font-size: var(--text-label); color: var(--ink-2); padding: var(--s-2) var(--s-3) var(--s-1); margin: 0; }
  .picker button { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); min-height: 40px; padding-inline: var(--s-3); border-radius: var(--r-thumb); text-align: start; color: var(--ink); }
  .picker button span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .picker button[aria-checked='true'] { color: var(--ink-2); }
  .picker button:focus-visible { outline-offset: -2px; }
  .picker__new { padding: var(--s-1); }
  .picker__new input { width: 100%; min-height: 40px; padding-inline: var(--s-3); border: 0; border-radius: var(--r-thumb); background: var(--chip); box-shadow: inset 0 0 0 1px var(--control-line); outline: none; user-select: text; -webkit-user-select: text; }
  .picker__new input:focus-visible { outline: 2px solid var(--focus); outline-offset: 1px; }
  @media (hover: hover) and (pointer: fine) { .picker button:hover { background: var(--chip); } }
  @media (prefers-reduced-motion: reduce) { .picker { animation: none; } }
</style>
