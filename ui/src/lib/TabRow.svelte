<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import Globe from '@lucide/svelte/icons/globe';
  import SettingsIcon from '@lucide/svelte/icons/settings';
  import Volume2 from '@lucide/svelte/icons/volume-2';
  import VolumeX from '@lucide/svelte/icons/volume-x';
  import { send } from './bridge';
  import NameField from './NameField.svelte';
  import type { TabInfo } from './messages';

  // One row of the tab list: DESIGN.md "Tab row". 40 px tall; 12 px inset, 16 px icon slot,
  // 12 px gap, title, 28 px close, 6 px inset. The grip replaces the icon on hover.
  let {
    tab,
    active,
    lifted = false,
    part = false,
    editing = false,
    onname,
    onactivate,
    onclose,
  }: { tab: TabInfo; active: boolean; lifted?: boolean; part?: boolean; editing?: boolean; onname?: (name: string | null) => void; onactivate: () => void; onclose: () => void } = $props();

  const host = $derived.by(() => {
    try {
      return new URL(tab.url).host.replace(/^www\./, '');
    } catch {
      return '';
    }
  });
  const title = $derived(tab.title || host || tab.url || 'New tab');

  // The speaker: shown while the page makes sound or is muted; a click mutes or unmutes it.
  function mute(e: MouseEvent) {
    e.stopPropagation();
    send('tab.mute', { id: String(tab.id), on: tab.muted ? '0' : '1' });
  }

  // Middle-click closes. The browser's own auxclick fires on button release.
  function aux(e: MouseEvent) {
    if (e.button === 1) {
      e.preventDefault();
      onclose();
    }
  }
</script>

<div class="tab" class:is-active={active} class:is-part={part} class:is-lifted={lifted} class:is-editing={editing} class:is-sleeping={!tab.loaded} data-tab={tab.id} onauxclick={aux} role="presentation">
  <span class="tab__grip" aria-hidden="true">
    <svg viewBox="0 0 8 14"><circle cx="2" cy="2" r="1.2" /><circle cx="6" cy="2" r="1.2" /><circle cx="2" cy="7" r="1.2" /><circle cx="6" cy="7" r="1.2" /><circle cx="2" cy="12" r="1.2" /><circle cx="6" cy="12" r="1.2" /></svg>
  </span>
  {#if editing}
    <span class="tab__main">
      {#if tab.favicon}<img class="tab__fav" src={tab.favicon} alt="" width="16" height="16" draggable="false" />{:else}<span class="gl" aria-hidden="true"><Globe size={16} strokeWidth={1.8} /></span>{/if}
      <NameField value={title} label="Name of the tab" placeholder="The page's title" ondone={(n) => onname?.(n)} />
    </span>
  {:else}
  <button class="tab__main" aria-current={active ? 'page' : undefined} aria-busy={tab.loading || undefined} aria-label={title} onclick={onactivate}>
    {#if tab.loading}
      <span class="tab__spin" role="img" aria-label="Loading"></span>
    {:else if tab.url === 'rimba://settings'}
      <span class="gl" aria-hidden="true"><SettingsIcon size={16} strokeWidth={1.8} /></span>
    {:else if tab.favicon}
      <img class="tab__fav" src={tab.favicon} alt="" width="16" height="16" draggable="false" />
    {:else}
      <span class="gl" aria-hidden="true"><Globe size={16} strokeWidth={1.8} /></span>
    {/if}
    <span class="tab__t">{title}</span>
  </button>
  {/if}
  {#if tab.muted || tab.audible}
    <button class="tab__snd" class:is-muted={tab.muted} aria-label={tab.muted ? 'Unmute tab' : 'Mute tab'} title={tab.muted ? 'Unmute tab' : 'Mute tab'} onclick={mute}>
      {#if tab.muted}<VolumeX size={14} strokeWidth={1.8} />{:else}<Volume2 size={14} strokeWidth={1.8} />{/if}
    </button>
  {/if}
  {#if !part && !editing}
    <button class="tab__x" data-anim="close" aria-label="Close tab" title="Close tab (Ctrl+W)" onclick={onclose}>
      <X size={12} strokeWidth={1.8} />
    </button>
  {/if}
</div>

<style>
  .tab {
    position: relative;
    display: flex;
    align-items: center;
    min-height: 40px;
    padding-inline: 0 6px;
    border-radius: var(--r-control);
    color: var(--ink-2);
    user-select: none;
    -webkit-user-select: none;
    touch-action: none;
    flex-shrink: 0;
  }
  .tab.is-active { background: var(--chip); color: var(--ink); box-shadow: var(--sh-small); }
  .tab.is-lifted { display: none; }
  .tab.is-editing { background: var(--chip); box-shadow: inset 0 0 0 1.5px var(--focus); }
  .tab.is-editing:active { transform: none; }
  .tab.is-editing .tab__grip { display: none; }
  /* One page of a split's row (Tabs.svelte .combo): no close of its own, a tighter inset, and
     the row (not the part) carries the chip. */
  .tab.is-part { padding-inline: 0; }
  .tab.is-part.is-active { background: transparent; box-shadow: none; }
  .tab.is-part .tab__main { gap: 8px; padding-inline: 10px 6px; }
  .tab.is-part .tab__grip { left: 14px; }
  .tab:active { transform: scale(0.985); transition: transform var(--t-press) var(--ease-out); }
  .tab__grip {
    position: absolute;
    left: 16px;
    top: 50%;
    margin-top: -7px;
    width: 8px;
    height: 14px;
    opacity: 0;
    color: var(--ink-3);
    pointer-events: none;
    transition: opacity var(--t-hover) var(--ease-out);
  }
  .tab__grip svg { width: 8px; height: 14px; fill: currentColor; display: block; }
  .tab__main {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    min-width: 0;
    min-height: 40px;
    padding-inline: 12px 8px;
    text-align: start;
    border-radius: var(--r-control);
    color: inherit;
  }
  .tab__main > :global(.gl), .tab__main > .tab__fav, .tab__main > .tab__spin {
    flex: 0 0 16px;
    width: 16px;
    height: 16px;
    transition: opacity var(--t-hover) var(--ease-out);
  }
  .gl { display: grid; place-items: center; color: var(--ink-3); }
  .tab__fav { border-radius: 3px; object-fit: contain; }
  .tab__t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .is-sleeping .tab__t { color: var(--ink-3); }
  .is-sleeping.is-active .tab__t { color: var(--ink); }
  .tab__spin {
    border-radius: var(--r-pill);
    border: 2px solid var(--line);
    border-top-color: var(--ink-2);
    animation: spin 800ms linear infinite; /* linear: a progress indicator */
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .tab__x {
    width: 28px;
    height: 28px;
    flex: 0 0 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--ink-3);
    opacity: 0;
  }
  .tab.is-active .tab__x, .tab:focus-within .tab__x { opacity: 1; }
  .tab__snd {
    width: 24px;
    height: 24px;
    flex: 0 0 24px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    color: var(--ink-2);
  }
  .tab__snd.is-muted { color: var(--ink-3); }
  .tab:focus-within:not(:hover) .tab__grip { opacity: 0; }
  @media (hover: hover) and (pointer: fine) {
    .tab:not(.is-active):hover { background: var(--well); color: var(--ink); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); }
    .tab:hover .tab__x { opacity: 1; }
    .tab__x:hover, .tab__snd:hover { background: var(--well-2); color: var(--ink); }
    .tab:hover .tab__grip { opacity: 1; }
    .tab:not(.is-editing):hover .tab__main > :global(.gl), .tab:not(.is-editing):hover .tab__main > .tab__fav, .tab:not(.is-editing):hover .tab__main > .tab__spin { opacity: 0; }
  }
  @media (prefers-reduced-motion: reduce) {
    .tab__spin { animation: none; }
    .tab:active { transform: none; }
  }
</style>
