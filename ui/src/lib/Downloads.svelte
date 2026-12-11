<script lang="ts">
  import FileDown from '@lucide/svelte/icons/file-down';
  import FileIcon from '@lucide/svelte/icons/file';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import { send } from './bridge';
  import type { DownloadInfo } from './messages';

  // The footer's downloads popup (DESIGN.md "Downloads"): this session's latest downloads in a
  // glass panel above the footer, drawn like the collapsed Shelf's peek. A finished row opens the
  // file (Rust only opens a path from its own list, and shows the folder for a file that would run
  // code); each row's folder button shows the file in its folder; the last row opens the Downloads
  // folder. Not in the Canopy concept: built from its Shelf peek and footer button.
  let { items, onclose }: { items: DownloadInfo[]; onclose: () => void } = $props();

  const SHOWN = 8;
  let panel: HTMLElement | undefined = $state();

  function size(n: number): string {
    if (n < 1024) return `${n} B`;
    const u = ['KB', 'MB', 'GB', 'TB'];
    let v = n / 1024;
    let i = 0;
    while (v >= 1024 && i < u.length - 1) {
      v /= 1024;
      i++;
    }
    return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${u[i]}`;
  }

  function status(d: DownloadInfo): string {
    switch (d.state) {
      case 'running':
        return d.total > 0
          ? `${Math.floor((d.received / d.total) * 100)} % · ${size(d.received)} of ${size(d.total)}`
          : `${size(d.received)}`;
      case 'done':
        return `${size(d.total || d.received)} · Done`;
      case 'cancelled':
        return 'Cancelled';
      default:
        return 'Failed';
    }
  }

  $effect(() => {
    panel?.querySelector<HTMLElement>('button:not(:disabled)')?.focus({ preventScroll: true });
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={panel}
  class="dl-pop"
  role="dialog"
  aria-label="Downloads"
  tabindex="-1"
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onclose();
    }
  }}
>
  <ul class="dl__list">
    {#each items.slice(0, SHOWN) as d (d.id)}
      <li class="dl__row" class:is-off={d.state !== 'done'} data-dl={d.id} data-state={d.state}>
        <button
          class="dl__open"
          disabled={d.state !== 'done'}
          title={d.state === 'done' ? `Open ${d.name}` : d.name}
          onclick={() => send('download.open', { id: String(d.id) })}
        >
          <span class="dl__ic" aria-hidden="true">
            {#if d.state === 'running'}<FileDown size={16} strokeWidth={1.8} />{:else}<FileIcon size={16} strokeWidth={1.8} />{/if}
          </span>
          <span class="dl__txt">
            <span class="dl__name">{d.name}</span>
            <span class="dl__st num">{status(d)}</span>
          </span>
        </button>
        <button class="dl__dir" aria-label="Show {d.name} in its folder" title="Show in folder" onclick={() => send('download.show', { id: String(d.id) })}>
          <FolderOpen size={16} strokeWidth={1.8} />
        </button>
        {#if d.state === 'running'}
          <span class="dl__bar" aria-hidden="true"><span class:is-unknown={!d.total} style:width={d.total ? `${(d.received / d.total) * 100}%` : '30%'}></span></span>
        {/if}
      </li>
    {/each}
  </ul>
  <button class="dl__folder" onclick={() => { send('download.folder'); onclose(); }}>
    <span>Open Downloads folder</span>
    <ChevronRight size={16} strokeWidth={1.7} />
  </button>
</div>

<style>
  /* The collapsed Shelf's peek panel (Shelf.svelte `.shelf.is-collapsed`), the same place and motion. */
  .dl-pop {
    position: absolute;
    left: var(--s-2);
    right: var(--s-2);
    bottom: calc(36px + var(--s-3));
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    padding: var(--s-1) var(--s-2) var(--s-2);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    animation: dlIn 220ms var(--ease-out) 1;
    outline: none;
  }
  @keyframes dlIn { from { opacity: 0; transform: translateY(14px); } to { opacity: 1; transform: none; } }

  .dl__list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .dl__row { position: relative; display: flex; align-items: center; min-width: 0; }
  .dl__open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: var(--target);
    padding: var(--s-1) calc(32px + var(--s-1)) var(--s-1) var(--s-2);
    border-radius: var(--r-thumb);
    text-align: start;
    color: var(--ink);
  }
  .dl__open:disabled { cursor: default; }
  .dl__open:not(:disabled):hover, .dl__row:focus-within .dl__open:not(:disabled) { background: var(--well); transition: background-color var(--t-hover) var(--ease-out); }
  .dl__open:not(:disabled):active { transform: scale(.98); transition: transform var(--t-press) var(--ease-out); }
  .dl__ic { display: inline-flex; color: var(--ink-3); flex-shrink: 0; }
  .dl__txt { display: flex; flex-direction: column; min-width: 0; line-height: 1.25; }
  .dl__name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dl__st { font-size: var(--text-label); color: var(--ink-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dl__row.is-off .dl__name { color: var(--ink-2); }
  .num { font-variant-numeric: tabular-nums; }

  /* The folder button: on the row's hover or keyboard focus, like the favourites' remove x. */
  .dl__dir {
    position: absolute;
    right: var(--s-1);
    width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
    border-radius: var(--r-thumb);
    color: var(--ink-3);
    opacity: 0;
    transition: opacity var(--t-hover) var(--ease-out);
  }
  .dl__row:hover .dl__dir, .dl__row:focus-within .dl__dir { opacity: 1; }
  .dl__dir:hover { color: var(--ink); background: var(--well-2); }

  .dl__bar { position: absolute; left: calc(var(--s-2) + 16px + var(--s-2)); right: calc(32px + var(--s-2)); bottom: 3px; height: 2px; border-radius: var(--r-pill); background: var(--line); overflow: hidden; }
  .dl__bar > span { display: block; height: 100%; border-radius: inherit; background: var(--moss); transition: width 240ms var(--ease-out); }
  .dl__bar > span.is-unknown { animation: dlSlide 1.2s var(--ease-move) infinite; }
  @keyframes dlSlide { from { transform: translateX(-100%); } to { transform: translateX(340%); } }

  /* "Open Downloads folder": the Shelf's "Box N ›" button. */
  .dl__folder {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-2);
    min-height: var(--target);
    padding-inline: var(--s-2);
    border-top: 1px solid var(--line);
    border-radius: 0 0 var(--r-thumb) var(--r-thumb);
    color: var(--ink-2);
  }
  .dl__folder:hover { background: var(--well); color: var(--ink); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); }
  .dl__folder:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }

  @media (prefers-reduced-motion: reduce) {
    .dl-pop { animation: dlFade 120ms var(--ease-out) 1; }
    .dl__bar > span.is-unknown { animation: none; }
    .dl__open:not(:disabled):active, .dl__folder:active { transform: none; }
  }
  @keyframes dlFade { from { opacity: 0; } to { opacity: 1; } }
</style>
