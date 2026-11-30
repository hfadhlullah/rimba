<script lang="ts">
  import { onMount, tick } from 'svelte';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import Inbox from '@lucide/svelte/icons/inbox';
  import { on, send } from './bridge';
  import type { MenuItem, MenuOpen } from './messages';

  // The page's right-click menu (DESIGN.md "Page menu"): an icon row (back, forward, reload,
  // Save to Box), then the groups for what was clicked and the page's items. Rust builds the
  // items, places the window at the pointer from the size reported here, and runs the choice.
  let menu = $state<MenuOpen | null>(null);
  let box: HTMLElement | undefined = $state();

  const icons: Record<string, typeof ArrowLeft> = { back: ArrowLeft, forward: ArrowRight, reload: RotateCw, 'page.box': Inbox };
  const anims: Record<string, string> = { back: 'back', forward: 'forward', reload: 'reload', 'page.box': 'panel' };

  /** Put `text` on the clipboard (the click is the user gesture it needs). */
  async function copy(text: string): Promise<boolean> {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      const t = document.createElement('textarea');
      t.value = text;
      document.body.append(t);
      t.select();
      const ok = document.execCommand('copy');
      t.remove();
      return ok;
    }
  }

  async function pick(it: MenuItem) {
    if (!menu || !it.enabled) return;
    const seq = String(menu.seq);
    // Copy link address: copied here, so Chromium's copy (and its bubble) is not used.
    const copied = it.copy ? await copy(it.copy) : false;
    send('menu.pick', { seq, id: it.id, copied: copied ? '1' : '0' });
  }

  function close() {
    if (menu) send('menu.close');
  }

  /** The enabled items in order: the icon row first, then the groups. */
  const items = () => Array.from(box?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? []);

  function step(by: number) {
    const all = items();
    if (!all.length) return;
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = at < 0 ? (by > 0 ? 0 : all.length - 1) : (at + by + all.length) % all.length;
    all[next].focus();
  }

  function key(e: KeyboardEvent) {
    if (!menu) return;
    if (e.key === 'Escape') { e.preventDefault(); return close(); }
    if (e.key === 'ArrowDown' || (e.key === 'Tab' && !e.shiftKey)) { e.preventDefault(); return step(1); }
    if (e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey)) { e.preventDefault(); return step(-1); }
    if (e.key === 'Home') { e.preventDefault(); return items()[0]?.focus(); }
    if (e.key === 'End') { e.preventDefault(); return items().at(-1)?.focus(); }
    const inRow = (document.activeElement as HTMLElement | null)?.closest('.row');
    if (inRow && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) { e.preventDefault(); return step(e.key === 'ArrowRight' ? 1 : -1); }
    if (e.key === 'Enter' || e.key === ' ') {
      const el = document.activeElement as HTMLButtonElement | null;
      if (el?.getAttribute('role') === 'menuitem') { e.preventDefault(); el.click(); }
      return;
    }
    // A letter goes to the next item whose label starts with it.
    if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
      const k = e.key.toLowerCase();
      const all = items().filter((b) => (b.dataset.label ?? '').toLowerCase().startsWith(k));
      if (!all.length) return;
      const at = all.indexOf(document.activeElement as HTMLButtonElement);
      all[(at + 1) % all.length].focus();
    }
  }

  onMount(() => {
    const offs = [
      on('menu.open', async (d) => {
        menu = d;
        await tick();
        if (!box) return;
        const r = box.getBoundingClientRect();
        send('menu.size', { seq: String(d.seq), w: String(Math.ceil(r.width)), h: String(Math.ceil(r.height)) });
        // Nothing focused until a key is used: the first arrow goes to the first item.
        (document.activeElement as HTMLElement | null)?.blur?.();
      }),
      on('menu.closed', () => (menu = null))
    ];
    return () => offs.forEach((off) => off());
  });
</script>

<svelte:window
  onkeydown={key}
  onblur={() => {
    // The keyboard went elsewhere (a click on the page or the sidebar): the menu closes.
    close();
  }}
/>

{#if menu}
  <div class="menu" role="menu" aria-label="Page menu" tabindex="-1" bind:this={box}>
    <div class="row" role="group" aria-label="Navigation">
      {#each menu.row as it (it.id)}
        {@const Icon = icons[it.id]}
        <button
          role="menuitem"
          class="ico"
          data-anim={anims[it.id]}
          data-id={it.id}
          data-label={it.label}
          aria-label={it.label}
          title={it.keys ? `${it.label} (${it.keys})` : it.label}
          disabled={!it.enabled}
          onclick={() => pick(it)}
        >
          {#if Icon}<Icon size={18} strokeWidth={1.7} />{/if}
        </button>
      {/each}
    </div>
    {#each menu.groups as group, g (g)}
      <div class="sep" role="separator"></div>
      <div role="group">
        {#each group as it (it.id)}
          <button role="menuitem" class="item" data-id={it.id} data-label={it.label} disabled={!it.enabled} onclick={() => pick(it)}>
            <span class="item__t">{it.label}</span>
            {#if it.keys}<kbd class="item__k">{it.keys}</kbd>{/if}
          </button>
        {/each}
      </div>
    {/each}
  </div>
{/if}

<style>
  :global(html), :global(body) { background: var(--bar-solid); }
  :global(html.osr), :global(html.osr body) { background: transparent; }
  /* The tab menu's panel (Tabs.svelte `.menu`), opaque: the window is a child of Rimba's window
     and is not blended (the strong glass over the desk colour, as the command bar). Rust sizes
     the window to this box, so it is never cut by the viewport. */
  .menu {
    position: absolute;
    left: 0;
    top: 0;
    width: max-content;
    min-width: 232px;
    max-width: 340px;
    box-sizing: border-box;
    padding: var(--s-1);
    border-radius: var(--r-control);
    background: var(--bar-solid);
    box-shadow: inset 0 1px 0 var(--glass-edge), inset 0 0 0 1px var(--glass-line);
    display: flex;
    flex-direction: column;
    outline: none;
  }
  .row { display: flex; justify-content: space-between; gap: 2px; }
  .ico {
    flex: 1;
    display: grid;
    place-items: center;
    height: 36px;
    border-radius: var(--r-thumb);
    color: var(--ink-2);
  }
  .item {
    display: flex;
    width: 100%;
    align-items: center;
    gap: var(--s-4);
    min-height: 32px;
    padding-inline: var(--s-3);
    border-radius: var(--r-thumb);
    text-align: start;
    color: var(--ink);
  }
  .item__t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .item__k { font: inherit; font-size: 0.8125rem; color: var(--ink-3); white-space: nowrap; }
  .ico:hover:not(:disabled), .item:hover:not(:disabled) { background: var(--well); color: var(--ink); transition: background-color var(--t-hover) var(--ease-out), color var(--t-hover) var(--ease-out); }
  .ico:active:not(:disabled), .item:active:not(:disabled) { transform: scale(0.985); transition: transform var(--t-press) var(--ease-out); }
  .ico:focus-visible, .item:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; background: var(--well); }
  .ico:disabled, .item:disabled { color: var(--ink-3); opacity: 0.55; }
  .sep { height: 1px; margin: var(--s-1) var(--s-2); background: var(--line); flex-shrink: 0; }
</style>
