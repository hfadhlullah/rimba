<script lang="ts">
  import { tick } from 'svelte';
  import Plus from '@lucide/svelte/icons/plus';
  import NameField from './NameField.svelte';
  import { send } from './bridge';
  import type { SpaceInfo } from './messages';

  // The spaces (Personal, Work) are folders in a cabinet. The favorites lie in the shown one
  // (`.folder`, Sidebar.svelte): its tab is joined to that body, the others stand behind it. At
  // rest only the edge of each tab shows, the shown one's higher; with the pointer on the favorites (`.cabinet`,
  // Sidebar.svelte) they rise with their names, over the gap under the address: nothing else
  // moves. They stand up too for the keyboard, a drag, a name being typed, the menu, and for a
  // moment when the shown space changes. Click goes to a space, double-click or the
  // right-click menu renames it. A tab or a favorite dropped on a name moves there (spaceDrop.ts).
  let { spaces, space }: { spaces: SpaceInfo[]; space: number } = $props();

  let strip: HTMLElement | undefined = $state();
  let editing = $state<number | 'new' | null>(null);
  let menu = $state<{ s: SpaceInfo; x: number; y: number } | null>(null);

  // More names than fit: the shown one is in view, and a cut edge fades. Sideways only
  // (`scrollIntoView` would also scroll the folders up out of their place at rest).
  let cut = $state({ start: false, end: false });
  function edges() {
    if (!strip) return;
    cut = { start: strip.scrollLeft > 1, end: strip.scrollLeft + strip.clientWidth < strip.scrollWidth - 1 };
  }
  $effect(() => {
    void space;
    void spaces.length;
    void editing;
    tick().then(() => {
      const el = strip?.querySelector<HTMLElement>('.is-edit') ?? strip?.querySelector<HTMLElement>('[aria-selected="true"]');
      if (!strip || !el) return;
      const [l, r] = [el.offsetLeft - 16, el.offsetLeft + el.offsetWidth + 16];
      if (l < strip.scrollLeft) strip.scrollLeft = l;
      else if (r > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = r - strip.clientWidth;
      edges();
    });
  });
  function wheel(e: WheelEvent) {
    if (!strip || e.deltaX || strip.scrollWidth <= strip.clientWidth) return;
    e.preventDefault();
    strip.scrollLeft += e.deltaY;
  }

  // The shown space changed (a click, Ctrl+Tab, a tab of another space): its name shows a moment.
  let peek = $state(false);
  let was: number | undefined;
  $effect(() => {
    const first = was === undefined || !was;
    const changed = was !== space;
    was = space;
    if (first || !changed) return;
    peek = true;
    const t = setTimeout(() => (peek = false), 1400);
    return () => clearTimeout(t);
  });

  function done(name: string | null) {
    const what = editing;
    editing = null;
    if (!name?.trim() || what === null) return;
    if (what === 'new') send('space.new', { name });
    else send('space.rename', { id: String(what), name });
  }

  function context(e: MouseEvent, s: SpaceInfo) {
    e.preventDefault();
    menu = { s, x: Math.min(e.clientX, window.innerWidth - 176), y: e.clientY };
  }

  function menuDo(what: 'rename' | 'delete') {
    const m = menu;
    menu = null;
    if (!m) return;
    if (what === 'rename') editing = m.s.id;
    else send('space.delete', { id: String(m.s.id) });
  }

  function key(e: KeyboardEvent) {
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    const all = Array.from(strip?.querySelectorAll<HTMLElement>('[role="tab"]') ?? []);
    const i = all.indexOf(e.target as HTMLElement);
    if (i < 0) return;
    e.preventDefault();
    all[(i + step + all.length) % all.length].focus();
  }
</script>

<svelte:window onblur={() => (menu = null)} />

<div class="spaces" class:is-open={editing !== null || menu !== null || peek}>
  <div class="spaces__row">
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div bind:this={strip} class="spaces__in" class:cut-start={cut.start} class:cut-end={cut.end} onscroll={edges} onwheel={wheel} role="tablist" aria-label="Spaces" onkeydown={key}>
    {#each spaces as s, i (s.id)}
      {#if editing === s.id}
        <span class="space is-edit"><NameField value={s.name} label="Name of the space" ondone={done} /></span>
      {:else}
        <button
          class="space"
          role="tab"
          data-space={s.id}
          aria-selected={s.id === space}
          tabindex={s.id === space ? 0 : -1}
          title={s.name}
          style:--i={Math.min(i, 6)}
          onclick={() => send('space.go', { id: String(s.id) })}
          ondblclick={() => (editing = s.id)}
          oncontextmenu={(e) => context(e, s)}
        >{s.name}</button>
      {/if}
    {/each}
    {#if editing === 'new'}
      <span class="space is-edit"><NameField value="" label="Name of the new space" placeholder="Work" ondone={done} /></span>
    {/if}
  </div>
  <button class="spaces__new" data-anim="plus" aria-label="New space" title="New space" style:--i={Math.min(spaces.length, 6)} onclick={() => (editing = 'new')}>
    <Plus size={14} strokeWidth={1.8} />
  </button>
  </div>
</div>

{#if menu}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="menu-scrim" onpointerdown={() => (menu = null)} oncontextmenu={(e) => { e.preventDefault(); menu = null; }}></div>
  <div class="menu" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
    <button role="menuitem" onclick={() => menuDo('rename')}>Rename space</button>
    {#if spaces.length > 1}
      <button role="menuitem" title="Its tabs and favorites go to the space beside it" onclick={() => menuDo('delete')}>Delete space</button>
    {/if}
  </div>
{/if}

<style>
  /* 14 px of room; the folders are 24 px tall and rise into the 12 px gap under the address. */
  .spaces { position: relative; height: 14px; flex-shrink: 0; min-width: 0; }
  .spaces__row { position: absolute; inset: auto 0 0; display: flex; align-items: flex-end; gap: 2px; min-width: 0; clip-path: inset(-8px -4px 0); }
  /* Clear of the body's round corners, and over its top line, so the shown tab opens into it. */
  .spaces__row { inset: auto 12px -1px; z-index: 1; }
  .spaces__in { --a: 0px; --b: 0px; mask-image: linear-gradient(to right, transparent, #000 var(--a), #000 calc(100% - var(--b)), transparent); position: relative; display: flex; gap: 2px; flex: 0 1 auto; min-width: 0; overflow-x: auto; overflow-y: hidden; scrollbar-width: none; padding-top: 4px; }
  .spaces__in.cut-start { --a: 18px; }
  .spaces__in.cut-end { --b: 18px; }
  .spaces__in::-webkit-scrollbar { display: none; }
  .space, .spaces__new {
    --down: 19px; /* what stays behind the favorites at rest: 5 px of the folder's edge shows */
    transform: translateY(var(--down));
    transition: transform var(--t-pick) var(--ease-out) 160ms, background-color var(--t-pick) var(--ease-out) 160ms, color var(--t-hover) var(--ease-out), opacity var(--t-pick) var(--ease-out) 160ms;
  }
  .space {
    position: relative;
    flex: 0 0 auto;
    display: block;
    max-width: 140px;
    height: 24px;
    padding-inline: 9px;
    border-radius: var(--r-thumb) var(--r-thumb) 0 0;
    background: var(--well-2);
    border-bottom: 1px solid var(--line);
    font-size: var(--text-label);
    line-height: 24px;
    color: transparent; /* only the edge at rest, never the top of a name */
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .space[aria-selected='true'] { --down: 15px; background: var(--folder); border: 1px solid var(--line); border-bottom: 0; padding-inline: 8px; }
  .spaces__new { flex: 0 0 24px; width: 24px; height: 24px; display: grid; place-items: center; border-radius: var(--r-thumb); color: var(--ink-3); opacity: 0; }

  /* Open: they come up one after the other, a little past their place and back. */
  :global(.cabinet:hover) .space, :global(.cabinet:hover) .spaces__new,
  :global(.cabinet:has(:focus-visible)) .space, :global(.cabinet:has(:focus-visible)) .spaces__new,
  :global(html.is-carrying) .space, :global(html.is-carrying) .spaces__new,
  .is-open .space, .is-open .spaces__new {
    --down: 0px;
    opacity: 1;
    transition: transform 300ms cubic-bezier(0.34, 1.45, 0.64, 1) calc(60ms + var(--i, 0) * 28ms), background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out), opacity var(--t-hover) var(--ease-out) calc(60ms + var(--i, 0) * 28ms);
  }
  :global(.cabinet:hover) .space, :global(.cabinet:has(:focus-visible)) .space, :global(html.is-carrying) .space, .is-open .space { background: var(--well); color: var(--ink-2); }
  :global(.cabinet:hover) .space[aria-selected='true'], :global(.cabinet:has(:focus-visible)) .space[aria-selected='true'], :global(html.is-carrying) .space[aria-selected='true'], .is-open .space[aria-selected='true'] { background: var(--folder); color: var(--ink); }
  :global(.cabinet) .space:not([aria-selected='true']):hover { color: var(--ink); background: var(--well-2); }
  .space:focus-visible { outline-offset: -2px; }
  :global(html.is-carrying) .space:global(.is-drop) { color: var(--ink); background: var(--drop-over); box-shadow: inset 0 0 0 1.5px var(--moss); }
  .is-open .space.is-edit { display: flex; align-items: center; width: 112px; background: var(--well); box-shadow: inset 0 0 0 1.5px var(--focus); }
  .spaces__new:hover { background: var(--well); color: var(--ink); }
  @media (prefers-reduced-motion: reduce) { .spaces .space, .spaces .spaces__new { transition: none !important; } }
  .menu-scrim { position: fixed; inset: 0; z-index: 8; }
  .menu {
    position: fixed;
    z-index: 9;
    min-width: 160px;
    padding: var(--s-1);
    border-radius: var(--r-control);
    background: var(--glass-strong);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    display: flex;
    flex-direction: column;
  }
  .menu button { min-height: 36px; padding-inline: var(--s-3); border-radius: var(--r-thumb); text-align: start; color: var(--ink); }
  .menu button:hover { background: var(--well); }
</style>
