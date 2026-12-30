<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Globe from '@lucide/svelte/icons/globe';
  import SettingsIcon from '@lucide/svelte/icons/settings';
  import Star from '@lucide/svelte/icons/star';
  import { on, send } from './bridge';
  import { hostOf } from './glyph';
  import type { SwitchItem } from './messages';

  // The Ctrl+Tab list (tabs/switcher.rs): the open favorites and tabs, space by space, as the
  // sidebar has them, each with a picture of its page. Rust owns the keys and the choice; a click
  // picks a card. Rust also sizes the window from these sizes (`size` there): cards of 182 x 146,
  // headings of 28, 6 between, 8 around. With no columns (Settings, Tab switcher: Simple) they are
  // plain rows of 40 with 2 between, and no pictures.
  let items = $state<SwitchItem[]>([]);
  let sel = $state(0);
  let cols = $state(2);
  let list: HTMLElement | undefined = $state();

  const many = $derived(new Set(items.map((i) => i.space_id)).size > 1);
  // All cards fit in one row: the spaces stand side by side, each heading over its own cards.
  const beside = $derived(many && cols > 0 && items.length <= cols);
  const count = (space: number) => items.filter((i) => i.space_id === space).length;

  function reveal() {
    tick().then(() => list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }));
  }

  onMount(() => {
    const offs = [
      on('switcher.show', (d) => {
        items = d.items;
        sel = d.sel;
        cols = d.cols;
        reveal();
      }),
      on('switcher.thumb', (d) => {
        const t = items.find((i) => i.id === d.id);
        if (t) t.thumb = d.thumb;
      }),
      on('switcher.sel', (d) => {
        sel = d.sel;
        reveal();
      }),
    ];
    return () => offs.forEach((off) => off());
  });
</script>

<div class="sw">
  <div bind:this={list} class="sw__list" class:is-plain={!cols} class:is-beside={beside} role="listbox" aria-label="Open tabs" style:--cols={cols}>
    {#each items as t, i (t.id)}
      {#if many && t.space_id !== items[i - 1]?.space_id}
        <div class="sw__space" role="presentation" style:grid-column={beside ? `span ${count(t.space_id)}` : undefined}>{t.space}</div>
      {/if}
      <button class="sw__row" role="option" aria-selected={i === sel} onclick={() => send('switcher.pick', { id: String(t.id) })}>
        {#if cols}
          <span class="sw__pic">
            {#if t.thumb}
              <img class="sw__shot" src={t.thumb} alt="" />
            {:else if t.favicon}
              <img src={t.favicon} alt="" width="28" height="28" />
            {:else}
              {#if t.url === 'rimba://settings'}<SettingsIcon size={28} strokeWidth={1.3} />{:else}<Globe size={28} strokeWidth={1.3} />{/if}
            {/if}
            {#if t.current}<span class="sw__now">This tab</span>{/if}
          </span>
        {/if}
        <span class="sw__line">
          <span class="sw__ic">
            {#if t.favicon}<img src={t.favicon} alt="" width="16" height="16" />{:else if t.url === 'rimba://settings'}<SettingsIcon size={16} strokeWidth={1.6} />{:else}<Globe size={16} strokeWidth={1.6} />{/if}
          </span>
          <span class="sw__t">{t.title || hostOf(t.url) || t.url || 'New tab'}</span>
          {#if t.fav}<span class="sw__star" title="Favorite"><Star size={13} strokeWidth={1.8} /></span>{/if}
          {#if !cols && t.current}<span class="sw__this">This tab</span>{/if}
        </span>
      </button>
    {/each}
  </div>
</div>

<style>
  :global(html), :global(body) { background: var(--sidebar-solid); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  .sw {
    position: absolute;
    inset: var(--pm-t, 0px) var(--pm-r, 0px) var(--pm-b, 0px) var(--pm-l, 0px);
    padding: var(--s-2);
    border-radius: 16px;
    background: var(--bar-solid);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
  }
  .sw__list {
    height: 100%;
    display: grid;
    grid-template-columns: repeat(var(--cols), 182px);
    gap: 6px;
    align-content: start;
    justify-content: center;
    overflow-y: auto;
    scrollbar-width: none;
    border-radius: var(--r-control);
  }
  .sw__space { grid-column: 1 / -1; height: 28px; display: flex; align-items: center; padding-inline: 6px; font-size: var(--text-label); color: var(--ink-2); }
  .sw__row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    height: 146px;
    min-width: 0;
    padding: 6px;
    border-radius: var(--r-control);
    text-align: start;
    color: var(--ink-2);
  }
  .sw__row:hover { background: var(--well); }
  .sw__row[aria-selected='true'] { background: var(--chip); color: var(--ink); box-shadow: inset 0 0 0 1.5px var(--moss); }
  .sw__pic { position: relative; flex: 0 0 106px; display: grid; place-items: center; overflow: hidden; border-radius: 6px; background: var(--well); color: var(--ink-3); }
  .sw__shot { width: 170px; height: 106px; object-fit: cover; }
  .sw__line { flex: 0 0 22px; display: flex; align-items: center; gap: var(--s-2); min-width: 0; padding-inline: 4px; }
  .sw__ic { flex: 0 0 16px; display: grid; place-items: center; color: var(--ink-3); }
  .sw__ic img { border-radius: 4px; object-fit: contain; }
  .sw__t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sw__star { display: inline-flex; color: var(--ink-3); }
  .sw__now { position: absolute; top: 6px; right: 6px; padding: 1px 7px; border-radius: 999px; background: var(--bar-solid); color: var(--ink); font-size: var(--text-label); white-space: nowrap; }
  .is-beside .sw__space { grid-row: 1; }
  .is-beside .sw__row { grid-row: 2; }
  .sw__this { font-size: var(--text-label); color: var(--ink-2); white-space: nowrap; }
  .is-plain { grid-template-columns: minmax(0, 1fr); gap: 2px; justify-content: stretch; }
  .is-plain .sw__space { padding-inline: var(--s-3); }
  .is-plain .sw__row { height: 40px; justify-content: center; padding: 0 var(--s-3); }
  .is-plain .sw__line { gap: var(--s-3); padding-inline: 0; }
</style>
