<script lang="ts">
  import FileDown from '@lucide/svelte/icons/file-down';
  import FileIcon from '@lucide/svelte/icons/file';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import X from '@lucide/svelte/icons/x';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import { send, WINDOWS } from './bridge';
  import type { DownloadInfo } from './messages';

  // The footer's downloads popup (DESIGN.md "Downloads"): this session's latest downloads in a
  // glass panel above the footer, drawn like the collapsed Shelf's peek. A finished row opens the
  // file (Rust only opens a path from its own list, and shows the folder for a file that would run
  // code). A running row can be stopped, a finished one shown in its folder or moved to the trash, a
  // stopped or failed one taken off the list; the status line names the button under the pointer,
  // where a tooltip would cover the next row. The last row opens the Downloads folder. Not in the Canopy concept: built from its Shelf peek and footer button.
  let { items, onclose }: { items: DownloadInfo[]; onclose: () => void } = $props();

  const SHOWN = 8;
  let panel: HTMLElement | undefined = $state();
  /** The button under the pointer or with the keyboard: its row's status line says what it does. */
  let hint = $state<{ id: number; text: string } | null>(null);

  function act(cmd: string, id: number) {
    hint = null;
    // The button goes with its row or its state: the keyboard stays in the popup (Esc).
    if (cmd !== 'download.show') panel?.focus({ preventScroll: true });
    send(cmd, { id: String(id) });
  }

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
        return 'Stopped';
      default:
        return 'Failed';
    }
  }

  $effect(() => {
    // The panel, not its first button: Enter must not stop a download by surprise.
    panel?.focus({ preventScroll: true });
  });
</script>

{#snippet button(d: DownloadInfo, cmd: string, text: string, label: string, Icon: typeof X)}
  <button
    class="dl__act"
    data-act={cmd}
    aria-label={label}
    onpointerenter={() => (hint = { id: d.id, text })}
    onpointerleave={() => (hint = null)}
    onfocus={() => (hint = { id: d.id, text })}
    onblur={() => (hint = null)}
    onclick={() => act(cmd, d.id)}
  >
    <Icon size={16} strokeWidth={1.8} />
  </button>
{/snippet}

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
            <span class="dl__st num">{hint?.id === d.id ? hint.text : status(d)}</span>
          </span>
        </button>
        <span class="dl__acts">
          {#if d.state === 'running'}
            {@render button(d, 'download.stop', 'Stop', `Stop ${d.name}`, X)}
          {:else if d.state === 'done'}
            {@render button(d, 'download.show', 'Show in folder', `Show ${d.name} in its folder`, FolderOpen)}
            {@render button(d, 'download.trash', WINDOWS ? 'Move to Recycle Bin' : 'Move to trash', `Move ${d.name} to the ${WINDOWS ? 'Recycle Bin' : 'trash'}`, Trash2)}
          {:else}
            {@render button(d, 'download.forget', 'Remove from list', `Remove ${d.name} from the list`, X)}
          {/if}
        </span>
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

  /* The row's buttons: on its hover or keyboard focus, like the favourites' remove x; Stop always.
     The name makes room for them only then. */
  .dl__acts { position: absolute; right: var(--s-1); display: flex; opacity: 0; transition: opacity var(--t-hover) var(--ease-out); }
  .dl__row:hover .dl__acts, .dl__row:focus-within .dl__acts, .dl__row[data-state='running'] .dl__acts { opacity: 1; }
  .dl__row[data-state='done']:hover .dl__open, .dl__row[data-state='done']:focus-within .dl__open { padding-right: calc(64px + var(--s-2)); }
  .dl__row[data-state='running'] .dl__open { padding-bottom: calc(var(--s-1) + 6px); }
  .dl__act {
    width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
    border-radius: var(--r-thumb);
    color: var(--ink-3);
  }
  .dl__act:hover, .dl__act:focus-visible { color: var(--ink); background: var(--well-2); }
  .dl__act:active { transform: scale(.94); transition: transform var(--t-press) var(--ease-out); }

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
    .dl__open:not(:disabled):active, .dl__folder:active, .dl__act:active { transform: none; }
  }
  @keyframes dlFade { from { opacity: 0; } to { opacity: 1; } }
</style>
