<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Palette from '@lucide/svelte/icons/palette';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import Search from '@lucide/svelte/icons/search';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import X from '@lucide/svelte/icons/x';
  import Plus from '@lucide/svelte/icons/plus';
  import Download from '@lucide/svelte/icons/download';
  import Moon from '@lucide/svelte/icons/moon';
  import SettingsSection from './SettingsSection.svelte';
  import { on, send } from './bridge';
  import type { EngineInfo, ImportBrowser } from './messages';

  // The Settings page (DESIGN.md "Settings"): four sections, two columns when wide and one
  // when narrow. Rust owns the values and the window; this page shows them (`settings.changed`),
  // sends each change at once (`settings.set` and friends) and shows what Rust answers
  // (`settings.note`, `settings.imports`). Nothing here is saved by the page itself.
  const THEMES = [
    { id: 'system', label: 'System' },
    { id: 'light', label: 'Light' },
    { id: 'dark', label: 'Dark' }
  ];
  const SLEEPS = [
    { id: 0, label: 'Never' },
    { id: 5, label: '5 min' },
    { id: 15, label: '15 min' },
    { id: 30, label: '30 min' },
    { id: 60, label: '1 hour' }
  ];
  const CLEARS = [
    { what: 'history', title: 'History', ask: 'Delete all browsing history? Tabs, favorites and your Box are kept.', done: 'Clear history' },
    { what: 'cookies', title: 'Cookies', ask: 'Delete all cookies? You will be signed out of sites.', done: 'Clear cookies' },
    { what: 'cache', title: 'Cache', ask: 'Delete the cache? Pages may load more slowly once.', done: 'Clear cache' }
  ];

  let theme = $state('system');
  let search = $state('duckduckgo');
  let adblock = $state(true);
  let favInBar = $state(true);
  let sleepMin = $state(15);
  let allow = $state<string[]>([]);
  let engines = $state<EngineInfo[]>([]);
  let site = $state('');
  let browsers = $state<ImportBrowser[]>([]);
  let scanned = $state(false);
  let notes = $state<Record<string, string>>({});
  let confirming = $state<string | null>(null);
  let host = $state('');
  let root: HTMLElement | undefined = $state();
  let hostInput: HTMLInputElement | undefined = $state();

  // The text typed in the "add a site" field as a host: a pasted address is cut down to it.
  const cleaned = $derived.by(() => {
    let t = host.trim().toLowerCase();
    t = t.replace(/^[a-z]+:\/\//, '').split(/[/?#]/)[0].split(':')[0];
    return t;
  });
  const valid = $derived(/^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$/.test(cleaned) && !cleaned.includes('..'));
  const canAddSite = $derived(site !== '' && !allow.includes(site));

  function set(key: string, value: string) {
    send('settings.set', { key, value });
  }

  function addHost(h: string) {
    send('settings.allow_add', { host: h });
    host = '';
  }

  function ask(what: string) {
    confirming = what;
    notes = { ...notes, [what]: '' };
    tick().then(() => root?.querySelector<HTMLElement>('[data-cancel]')?.focus());
  }

  function run(what: string) {
    confirming = null;
    send('settings.clear', { what });
  }

  function importFrom(b: ImportBrowser) {
    notes = { ...notes, [`import-${b.id}`]: 'Importing…' };
    send('settings.import', { browser: b.id });
  }

  function onKey(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    if (confirming) {
      const was = confirming;
      confirming = null;
      tick().then(() => root?.querySelector<HTMLElement>(`[data-clear="${was}"]`)?.focus());
    } else send('settings.close', { back: '1' });
  }

  onMount(() => {
    const offs = [
      on('settings.changed', (d) => {
        theme = d.theme;
        search = d.search;
        adblock = d.adblock;
        favInBar = d.favInBar;
        sleepMin = d.sleepMin;
        allow = d.allow;
        engines = d.engines;
        site = d.site;
      }),
      on('settings.open', () => {
        confirming = null;
        notes = {};
        host = '';
        scanned = false;
        send('settings.scan');
        tick().then(() => root?.focus());
      }),
      on('settings.imports', (d) => {
        browsers = d.browsers;
        scanned = true;
      }),
      on('settings.note', (d) => (notes = { ...notes, [d.what]: d.text }))
    ];
    send('settings.get');
    return () => offs.forEach((off) => off());
  });
</script>

<svelte:window onkeydown={onKey} />

<div bind:this={root} class="settings" tabindex="-1" role="region" aria-label="Settings">
  <div class="settings__in">
    <header class="head">
      <h1 class="head__t">Settings</h1>
      <button class="head__x" aria-label="Close settings" title="Close (Esc)" onclick={() => send('settings.close', { back: '1' })}>
        <X size={20} strokeWidth={1.6} />
      </button>
    </header>

    <div class="cols">
      <div class="col">
        <SettingsSection title="Appearance">
          {#snippet icon()}<Palette size={18} strokeWidth={1.6} />{/snippet}
          <div class="row">
            <div class="row__t"><span class="lbl">Theme</span><span class="sub">For Rimba's own windows. Sites keep following the system.</span></div>
            <div class="seg" role="radiogroup" aria-label="Theme">
              {#each THEMES as t}
                <button class="seg__b" role="radio" aria-checked={theme === t.id} data-theme-id={t.id} onclick={() => set('theme', t.id)}>{t.label}</button>
              {/each}
            </div>
          </div>
        </SettingsSection>

        <SettingsSection title="Memory">
          {#snippet icon()}<Moon size={18} strokeWidth={1.6} />{/snippet}
          <div class="row row--col">
            <div class="row__t"><span class="lbl">Put inactive tabs to sleep</span><span class="sub">A tab you have not looked at for this long frees its memory and reloads when you open it.</span></div>
            <div class="seg seg--wrap" role="radiogroup" aria-label="Put inactive tabs to sleep">
              {#each SLEEPS as o (o.id)}
                <button class="seg__b" role="radio" aria-checked={sleepMin === o.id} data-sleep={o.id} onclick={() => set('sleep_min', String(o.id))}>{o.label}</button>
              {/each}
            </div>
          </div>
        </SettingsSection>

        <SettingsSection title="Ad blocking">
          {#snippet icon()}<ShieldCheck size={18} strokeWidth={1.6} />{/snippet}
          <div class="row">
            <div class="row__t"><span class="lbl" id="l-adblock">Block ads and trackers</span><span class="sub">Applies to every site, except the ones below.</span></div>
            <button class="sw" role="switch" aria-checked={adblock} aria-labelledby="l-adblock" data-switch="adblock" onclick={() => set('adblock', adblock ? '0' : '1')}><span class="sw__k"></span></button>
          </div>
          <div class="row row--col">
            <div class="row__t"><span class="lbl">Sites where blocking is off</span></div>
            {#if allow.length === 0}
              <p class="sub">None yet.</p>
            {:else}
              <ul class="sites" aria-label="Sites where blocking is off">
                {#each allow as h (h)}
                  <li class="site">
                    <span class="site__h">{h}</span>
                    <button class="ib" aria-label={`Block ads on ${h} again`} title="Remove" data-remove={h} onclick={() => send('settings.allow_remove', { host: h })}><X size={16} strokeWidth={1.8} /></button>
                  </li>
                {/each}
              </ul>
            {/if}
            <form class="add" onsubmit={(e) => { e.preventDefault(); if (valid) addHost(cleaned); }}>
              <input bind:this={hostInput} bind:value={host} class="field" placeholder="example.com" aria-label="Add a site" spellcheck="false" autocomplete="off" />
              <button class="btn" type="submit" disabled={!valid}><Plus size={16} strokeWidth={1.8} /> Add</button>
            </form>
            {#if canAddSite}
              <button class="btn btn--quiet" data-add-site onclick={() => addHost(site)}><Plus size={16} strokeWidth={1.8} /> Add {site}</button>
            {/if}
          </div>
        </SettingsSection>
      </div>

      <div class="col">
        <SettingsSection title="Search & Box">
          {#snippet icon()}<Search size={18} strokeWidth={1.6} />{/snippet}
          <div class="row row--col">
            <div class="row__t"><span class="lbl">Search engine</span><span class="sub">Used for what you type in the command bar.</span></div>
            <div class="seg seg--wrap" role="radiogroup" aria-label="Search engine">
              {#each engines as e (e.id)}
                <button class="seg__b" role="radio" aria-checked={search === e.id} data-engine={e.id} onclick={() => set('search', e.id)}>{e.name}</button>
              {/each}
            </div>
          </div>
          <div class="row row--col">
            <div class="row__t"><span class="lbl">Import bookmarks</span><span class="sub">They land in the Box, in a collection of their own. Importing twice adds nothing new.</span></div>
            {#if !scanned}
              <p class="sub">Looking for browsers…</p>
            {:else if browsers.length === 0}
              <p class="sub" data-imports="none">No Chrome or Firefox bookmarks found.</p>
            {/if}
            {#each browsers as b (b.id)}
              <div class="imp" data-import={b.id}>
                <div class="imp__t">
                  {#each b.profiles as p}
                    <span class="imp__p">{b.name}, {p.name}: {p.broken ? "can't read this one" : `${p.count} bookmark${p.count === 1 ? '' : 's'}`}</span>
                  {/each}
                </div>
                <button class="btn" data-import-btn={b.id} disabled={b.total === 0} onclick={() => importFrom(b)}><Download size={16} strokeWidth={1.8} /> Import</button>
              </div>
              {#if notes[`import-${b.id}`]}<p class="note" role="status" data-note={`import-${b.id}`}>{notes[`import-${b.id}`]}</p>{/if}
            {/each}
            <!-- An answer for a browser that is not in the list (nothing was found for it). -->
            {#each ['chrome', 'firefox'] as id}
              {#if !browsers.some((b) => b.id === id) && notes[`import-${id}`]}<p class="note" role="status" data-note={`import-${id}`}>{notes[`import-${id}`]}</p>{/if}
            {/each}
          </div>
          <div class="row">
            <div class="row__t"><span class="lbl" id="l-fav">Favorites in the command bar</span><span class="sub">Your Favorites stay in the sidebar either way.</span></div>
            <button class="sw" role="switch" aria-checked={favInBar} aria-labelledby="l-fav" data-switch="fav_in_bar" onclick={() => set('fav_in_bar', favInBar ? '0' : '1')}><span class="sw__k"></span></button>
          </div>
        </SettingsSection>

        <SettingsSection title="Privacy">
          {#snippet icon()}<Trash2 size={18} strokeWidth={1.6} />{/snippet}
          {#each CLEARS as c (c.what)}
            <div class="row row--col" data-clear-row={c.what}>
              {#if confirming === c.what}
                <div class="row__t"><span class="lbl">{c.ask}</span></div>
                <div class="btns" role="alertdialog" aria-label={c.ask}>
                  <button class="btn btn--solid" data-confirm={c.what} onclick={() => run(c.what)}>Delete</button>
                  <button class="btn" data-cancel onclick={() => (confirming = null)}>Cancel</button>
                </div>
              {:else}
                <div class="clear">
                  <div class="row__t"><span class="lbl">{c.title}</span>{#if notes[c.what]}<span class="sub" role="status" data-note={c.what}>{notes[c.what]}</span>{/if}</div>
                  <button class="btn" data-clear={c.what} onclick={() => ask(c.what)}>{c.done}</button>
                </div>
              {/if}
            </div>
          {/each}
        </SettingsSection>
      </div>
    </div>
  </div>
</div>

<style>
  :global(html), :global(body) { background: var(--box-bg); }
  .settings {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: none;
    background: var(--box-bg);
    color: var(--ink);
    padding: 0 var(--s-6) var(--s-8);
    outline: none;
  }
  .settings__in { width: min(1080px, 100%); margin: 0 auto; }
  .head { display: flex; align-items: center; justify-content: space-between; padding: var(--s-6) 0 var(--s-5); }
  .head__t { margin: 0; font-family: var(--font-display); font-weight: var(--w-regular); font-size: var(--text-title); line-height: 1.05; letter-spacing: -0.01em; }
  .head__x { display: grid; place-items: center; width: var(--target); height: var(--target); border-radius: var(--r-control); color: var(--ink-2); }
  .head__x:hover { background: var(--well); color: var(--ink); }

  /* Two columns when wide, one when narrow. */
  .cols { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s-5); align-items: start; }
  .col { display: flex; flex-direction: column; gap: var(--s-5); min-width: 0; }
  @media (max-width: 900px) { .cols { grid-template-columns: minmax(0, 1fr); } .settings { padding-inline: var(--s-4); } }

  .row { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); padding: var(--s-4); min-height: 64px; }
  .row--col { flex-direction: column; align-items: stretch; gap: var(--s-3); }
  .row__t { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .lbl { font-size: var(--text-body); color: var(--ink); }
  .sub { font-size: var(--text-label); color: var(--ink-2); margin: 0; }
  .note { margin: 0; font-size: var(--text-label); color: var(--moss-ink); }

  /* A segmented control: the chosen segment is a raised chip, as the selected row of the bar. */
  .seg { display: inline-flex; gap: 2px; padding: 3px; border-radius: var(--r-control); background: var(--well); flex-shrink: 0; }
  .seg--wrap { flex-wrap: wrap; align-self: flex-start; }
  .seg__b { min-height: 38px; padding-inline: var(--s-4); border-radius: var(--r-thumb); color: var(--ink-2); }
  .seg__b:hover { color: var(--ink); }
  .seg__b[aria-checked='true'] { background: var(--chip); color: var(--ink); font-weight: var(--w-bold); box-shadow: var(--sh-small); }
  .seg__b:active { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }

  .sw { position: relative; width: 48px; height: 28px; border-radius: var(--r-pill); background: var(--well-2); box-shadow: inset 0 0 0 1px var(--control-line); flex-shrink: 0; transition: background-color var(--t-hover) var(--ease-out); }
  .sw__k { position: absolute; top: 3px; left: 3px; width: 22px; height: 22px; border-radius: var(--r-pill); background: var(--chip); box-shadow: var(--sh-small); transition: transform var(--t-hover) var(--ease-out); }
  .sw[aria-checked='true'] { background: var(--moss); box-shadow: none; }
  .sw[aria-checked='true'] .sw__k { transform: translateX(20px); }

  .btn { display: inline-flex; align-items: center; justify-content: center; gap: var(--s-1); min-height: 40px; padding-inline: var(--s-4); border-radius: var(--r-control); background: var(--chip); color: var(--ink); box-shadow: inset 0 0 0 1px var(--control-line); white-space: nowrap; }
  .btn:hover:not(:disabled) { background: var(--well); }
  .btn:active:not(:disabled) { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .btn:disabled { color: var(--ink-3); box-shadow: inset 0 0 0 1px var(--line); cursor: default; }
  .btn--quiet { align-self: flex-start; box-shadow: none; background: var(--well); }
  .btn--solid { background: var(--ink); color: var(--chip); box-shadow: none; }
  .btn--solid:hover:not(:disabled) { background: var(--ink-2); }
  .btns { display: flex; gap: var(--s-2); }
  .clear { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); }

  .field { flex: 1; min-width: 0; min-height: 40px; padding-inline: var(--s-3); border: 0; border-radius: var(--r-control); background: var(--chip); box-shadow: inset 0 0 0 1px var(--control-line); outline: none; user-select: text; -webkit-user-select: text; }
  .field:focus-visible { outline: 2px solid var(--focus); outline-offset: 1px; }
  .field::placeholder { color: var(--ink-3); }
  .add { display: flex; gap: var(--s-2); }

  .sites { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; border-radius: var(--r-control); background: var(--well); }
  .site { display: flex; align-items: center; justify-content: space-between; gap: var(--s-2); padding-inline: var(--s-3) var(--s-1); min-height: 40px; }
  .site + .site { border-top: 1px solid var(--line); }
  .site__h { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ib { display: grid; place-items: center; width: 36px; height: 36px; border-radius: var(--r-thumb); color: var(--ink-2); }
  .ib:hover { background: var(--well-2); color: var(--ink); }

  .imp { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); padding: var(--s-2) var(--s-3); border-radius: var(--r-control); background: var(--well); }
  .imp__t { display: flex; flex-direction: column; gap: 2px; min-width: 0; font-size: var(--text-label); color: var(--ink-2); font-variant-numeric: tabular-nums; }
</style>
