<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { on, send, WINDOWS } from './bridge';
  import RimbaMark from './RimbaMark.svelte';
  import type { CollectionInfo, EngineInfo, ExtensionInfo, ImportBrowser, UpdateState } from './messages';

  // The Settings page (DESIGN.md "Settings"), the concept's page: a section list on the left
  // and one section at a time on the right. Rust owns the values and the window; this page shows
  // them (`settings.changed`), sends each change at once (`settings.set` and friends) and shows
  // what Rust answers (`settings.note`, `settings.imports`). Nothing here is saved by the page.
  const SECTIONS = [
    ['appearance', 'Appearance'],
    ['adblock', 'Ad blocking'],
    ['search', 'Search and Box'],
    ['privacy', 'Privacy'],
    ['memory', 'Memory'],
    ['vault', 'Rimba Vault'],
    ['extensions', 'Extensions'],
    ['about', 'About']
  ] as const;
  // The user agent gives the major version only (the rest reads 0.0.0).
  const ENGINE = /Chrome\/(\d+)/.exec(navigator.userAgent)?.[1] ?? '';
  const THEMES: [string, string][] = [['system', 'System'], ['light', 'Light'], ['dark', 'Dark']];
  const PALETTES: [string, string][] = [['green', 'Green'], ['mono', 'Monochrome']];
  const SWITCHERS: [string, string][] = [['preview', 'Preview'], ['simple', 'Simple']];
  const REVEALS: [string, string][] = [['instant', 'Instant'], ['short', 'Short'], ['relaxed', 'Relaxed']];
  const SLEEPS: [string, string][] = [['0', 'Never'], ['5', '5 min'], ['15', '15 min'], ['30', '30 min'], ['60', '1 hour']];
  const COUNTS: [string, string][] = [['6', '6'], ['9', '9']];
  const CLEARS: [string, string][] = [['history', 'History'], ['cookies', 'Cookies'], ['cache', 'Cache']];
  const KEYS: [string, string][] = [
    ['Ctrl+T', 'New tab, search'],
    ['Ctrl+L', 'Edit address'],
    ['Ctrl+S', 'Pin the sidebar'],
    ['Ctrl+D', 'Save this page'],
    ['Ctrl+B', 'Open the Box'],
    ['Ctrl+,', 'Settings'],
    ['Ctrl+W', 'Close tab'],
    ['Ctrl+Shift+T', 'Reopen a closed tab'],
    ['Alt+Shift+↑ / ↓', 'Move a tab'],
    ['Esc', 'Close, stop, leave the Box']
  ];

  let section = $state<(typeof SECTIONS)[number][0]>('appearance');
  let theme = $state('system');
  let palette = $state('green');
  let switcher = $state('preview');
  let vaultOn = $state(false);
  let storage = $state('cloud');
  let localAvailable = $state(false);
  let localRunning = $state(false);
  let localUsers = $state(0);
  let signupOpen = $state(false);
  let backupDays = $state(-1);
  const storageHint = $derived(
    storage === 'local'
      ? 'On this PC only, encrypted with your master password. Back it up: it is your only copy.'
      : 'Bitwarden’s servers, encrypted with your master password, syncs to your phone.'
  );
  const backupText = $derived(backupDays < 0 ? 'Never backed up' : backupDays === 0 ? 'Backed up today' : `Last backup ${backupDays} day${backupDays === 1 ? '' : 's'} ago`);
  const backupDue = $derived(storage === 'local' && localUsers > 0 && (backupDays < 0 || backupDays >= 30));
  // Updates (About): Rust says how far it is, this page only shows it.
  let update = $state<UpdateState>({ state: 'idle', version: __RIMBA_VERSION__, next: '', megabytes: 0, percent: 0, text: '' });
  const updateHint = $derived.by(() => {
    const next = `Rimba ${update.next}`;
    switch (update.state) {
      case 'checking': return 'Checking…';
      case 'current': return 'Rimba is up to date.';
      case 'none': return 'No update is out yet.';
      case 'available': return `${next} is out (${update.megabytes} MB).`;
      case 'downloading': return `Downloading ${next}: ${update.percent}%`;
      case 'ready': return update.text || `${next} is downloaded. Rimba closes and opens again with your tabs.`;
      case 'installing': return `Installing ${next}…`;
      case 'manual': return `${next} is out. ${update.text}`;
      case 'error': return update.text;
      default: return 'Rimba looks for a new version only when you ask.';
    }
  });
  // One button at a time: its words and what it asks for.
  const updateStep = $derived<[string, string]>(
    update.state === 'available' ? ['Update now', 'update.download']
      : update.state === 'downloading' ? ['Cancel', 'update.cancel']
      : update.state === 'ready' ? ['Restart and update', 'update.install']
      : update.state === 'manual' ? ['Open the download page', 'update.page']
      : [update.state === 'error' ? 'Try again' : 'Check for updates', 'update.check']
  );
  let extensions = $state<ExtensionInfo[]>([]);
  // Rimba Vault's own state, read from the extension when the section is shown.
  let vault = $state<{ signedIn: boolean; email: string; fill: boolean; locked: boolean; read: boolean }>({ signedIn: false, email: '', fill: true, locked: false, read: false });
  let vaultNote = $state('');
  let search = $state('duckduckgo');
  let adblock = $state(true);
  let favInBar = $state(true);
  let sleepMin = $state(15);
  let reveal = $state('instant');
  let startPinned = $state(false);
  let shelfCount = $state(6);
  let throwTo = $state(0);
  let shelfCollapsed = $state(false);
  let listEasylist = $state(true);
  let listEasyprivacy = $state(true);
  let listFanboy = $state(true);
  let cosmetic = $state(true);
  let predict = $state(true);
  let blockedToday = $state(0);
  let collections = $state<CollectionInfo[]>([]);
  let allow = $state<string[]>([]);
  let engines = $state<EngineInfo[]>([]);
  let site = $state('');
  let browsers = $state<ImportBrowser[]>([]);
  let notes = $state<Record<string, string>>({});
  let scanned = $state(false);
  let picked = $state<Record<string, boolean>>({ history: true, cookies: true, cache: true });
  let confirming = $state(false);
  let cleared = $state('');
  let host = $state('');
  let hostError = $state('');
  let root: HTMLElement | undefined = $state();
  let fadeTop = $state(false);
  let fadeBottom = $state(false);
  // A soft fade at the top or bottom edge shows only when there is more to scroll to.
  function fades() {
    if (!root) return;
    fadeTop = root.scrollTop > 0;
    fadeBottom = root.scrollTop + root.clientHeight < root.scrollHeight - 1;
  }
  $effect(() => {
    void section;
    void allow.length;
    void confirming;
    queueMicrotask(fades);
  });

  const pickedList = $derived(CLEARS.filter(([k]) => picked[k]).map(([k]) => k));
  const title = $derived(SECTIONS.find((s) => s[0] === section)![1]);
  const canAddSite = $derived(site !== '' && !allow.includes(site));

  function set(key: string, value: string) {
    send('settings.set', { key, value });
  }

  // A pasted address is cut down to its host; a site is dots and letters, or localhost.
  function addHost(e: Event) {
    e.preventDefault();
    let t = host.trim().toLowerCase().replace(/^[a-z]+:\/\//, '').split(/[/?#]/)[0].split(':')[0];
    t = t.replace(/^www\./, '');
    if (!/^[a-z0-9-]+(\.[a-z0-9-]+)+$|^localhost$/.test(t)) {
      hostError = 'Enter a site like example.com';
      host = t;
      return;
    }
    hostError = '';
    host = '';
    send('settings.allow_add', { host: t });
  }

  function go(id: (typeof SECTIONS)[number][0]) {
    if (id === section) return;
    section = id;
    confirming = false;
    if (id === 'vault' && vaultOn) send('vault.state');
  }

  function vaultLock() {
    send('vault.lock');
    vaultNote = 'Locking…';
  }
  function vaultFill(on: boolean) {
    vault = { ...vault, fill: on };
    send('vault.fill', { on: on ? '1' : '0' });
  }

  function seg(e: KeyboardEvent) {
    const b = (e.target as HTMLElement).closest<HTMLElement>('.seg__b');
    if (!b || !/^Arrow(Left|Right|Up|Down)$/.test(e.key)) return;
    e.preventDefault();
    const all = Array.from(b.parentElement!.querySelectorAll<HTMLElement>('.seg__b'));
    const i = all.indexOf(b);
    const n = all[(i + (e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length];
    n.focus();
    n.click();
  }

  function clearNow() {
    const what = pickedList.join(', ');
    for (const k of pickedList) send('settings.clear', { what: k });
    confirming = false;
    cleared = `Cleared ${what}`;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    if (confirming) confirming = false;
    else send('settings.close', { back: '1' });
  }

  onMount(() => {
    const offs = [
      on('update.state', (d) => (update = d)),
      on('settings.changed', (d) => {
        theme = d.theme;
        palette = d.palette;
        switcher = d.switcher;
        vaultOn = d.vault;
        storage = d.vaultStorage;
        localAvailable = d.vaultLocalAvailable;
        localRunning = d.vaultLocalRunning;
        localUsers = d.vaultLocalUsers;
        signupOpen = d.vaultSignupOpen;
        backupDays = d.vaultBackupDays;
        extensions = d.extensions;
        search = d.search;
        adblock = d.adblock;
        favInBar = d.favInBar;
        sleepMin = d.sleepMin;
        allow = d.allow;
        engines = d.engines;
        site = d.site;
        reveal = d.reveal;
        startPinned = d.startPinned;
        shelfCount = d.shelfCount;
        throwTo = d.throwTo;
        shelfCollapsed = d.shelfCollapsed;
        listEasylist = d.listEasylist;
        listEasyprivacy = d.listEasyprivacy;
        listFanboy = d.listFanboy;
        cosmetic = d.cosmetic;
        predict = d.predict;
        blockedToday = d.blockedToday;
        collections = d.collections;
      }),
      on('settings.open', () => {
        section = 'appearance';
        confirming = false;
        cleared = '';
        notes = {};
        host = '';
        hostError = '';
        scanned = false;
        send('settings.scan');
        tick().then(() => root?.focus());
      }),
      on('settings.imports', (d) => {
        browsers = d.browsers;
        scanned = true;
      }),
      on('settings.note', (d) => (notes = { ...notes, [d.what]: d.text })),
      // The vault's answers (from the extension's own page): state, or what an action did.
      on('vault.state', (d) => {
        if (d.signedIn !== undefined) {
          vault = { signedIn: d.signedIn, email: d.email ?? '', fill: d.fill ?? true, locked: d.locked ?? false, read: true };
          if (vaultNote === 'Locking…') vaultNote = vault.locked ? 'Locked' : 'Could not lock';
        } else if (d.fill !== undefined) vault = { ...vault, fill: d.fill };
      })
    ];
    send('settings.get');
    send('update.get');
    return () => offs.forEach((off) => off());
  });

  const foundBrowser = (id: string) => browsers.find((b) => b.id === id && b.total > 0);
  function importFrom(id: string) {
    notes = { ...notes, [`import-${id}`]: 'Importing…' };
    send('settings.import', { browser: id });
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- A segmented control: one radio group, arrow keys move between segments. -->
{#snippet segment(label: string, id: string, opts: [string, string][], current: string, attr: string, key: string)}
  <div class="seg" role="radiogroup" aria-labelledby={id} onkeydown={seg} tabindex="-1">
    {#each opts as [v, text] (v)}
      <button class="seg__b" role="radio" aria-checked={current === v} tabindex={current === v ? 0 : -1} {...{ [attr]: v }} onclick={() => set(key, v)}>{text}</button>
    {/each}
  </div>
{/snippet}

{#snippet vaultToggle()}
  <button class="sw" role="switch" aria-checked={vault.fill} aria-labelledby="lFill" data-vault-fill onclick={() => vaultFill(!vault.fill)}><span class="sw__k"></span></button>
{/snippet}

{#snippet toggle(id: string, on: boolean, key: string, disabled = false)}
  <button class="sw" role="switch" aria-checked={on} aria-labelledby={id} data-switch={key} {disabled} onclick={() => set(key, on ? '0' : '1')}><span class="sw__k"></span></button>
{/snippet}

<div bind:this={root} class="settings" class:fade-top={fadeTop} class:fade-bottom={fadeBottom} tabindex="-1" role="region" aria-label="Settings" onscroll={fades}>
  <div class="setpage">
    <nav class="set__nav" aria-label="Settings sections">
      {#each SECTIONS as [id, name] (id)}
        <button class="set__nl" aria-current={section === id ? 'page' : undefined} data-sec={id} onclick={() => go(id)}>{name}</button>
      {/each}
    </nav>
    <section class="set__main" aria-labelledby="setH">
      <h1 id="setH">{title}</h1>

      {#if section === 'appearance'}
        <div class="set__row"><div class="set__l"><span class="set__label" id="lTheme">Theme</span></div><div class="set__c">{@render segment('Theme', 'lTheme', THEMES, theme, 'data-theme-id', 'theme')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lPalette">Colour</span></div><div class="set__c">{@render segment('Colour', 'lPalette', PALETTES, palette, 'data-palette-id', 'palette')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lSwitcher">Tab switcher</span><span class="set__hint">Hold Ctrl+Tab: pictures of the pages, or a plain list</span></div><div class="set__c">{@render segment('Tab switcher', 'lSwitcher', SWITCHERS, switcher, 'data-switcher', 'switcher')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lReveal">Sidebar reveal</span></div><div class="set__c">{@render segment('Sidebar reveal', 'lReveal', REVEALS, reveal, 'data-reveal', 'reveal')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lPin">Start with sidebar pinned</span></div><div class="set__c">{@render toggle('lPin', startPinned, 'start_pinned')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lShelf">Shelf collapsed by default</span></div><div class="set__c">{@render toggle('lShelf', shelfCollapsed, 'shelf_collapsed')}</div></div>
      {:else if section === 'adblock'}
        <div class="set__row"><div class="set__l"><span class="set__label" id="lBlock">Built-in blocker</span></div><div class="set__c">{@render toggle('lBlock', adblock, 'adblock')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lToday">Blocked today</span></div><div class="set__c"><span class="set__num" data-blocked-today>{adblock || blockedToday ? blockedToday.toLocaleString('en') : '0'}</span></div></div>
        <h2 class="set__h2">Filter lists</h2>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lEasylist">EasyList</span></div><div class="set__c">{@render toggle('lEasylist', listEasylist, 'list_easylist', !adblock)}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lEasyprivacy">EasyPrivacy</span></div><div class="set__c">{@render toggle('lEasyprivacy', listEasyprivacy, 'list_easyprivacy', !adblock)}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lFanboy">Annoyances</span><span class="set__hint">Cookie banners, chat and social widgets (Fanboy's list)</span></div><div class="set__c">{@render toggle('lFanboy', listFanboy, 'list_fanboy', !adblock)}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lCosmetic">Hide ad boxes</span><span class="set__hint">The empty spaces blocked ads leave behind</span></div><div class="set__c">{@render toggle('lCosmetic', cosmetic, 'cosmetic', !adblock)}</div></div>
        <h2 class="set__h2" id="lAllow">Off on these sites</h2>
        <ul class="set__list" aria-labelledby="lAllow">
          {#each allow as h (h)}
            <li><span>{h}</span><button class="btn btn--text" aria-label={`Remove ${h}`} data-remove={h} onclick={() => send('settings.allow_remove', { host: h })}>Remove</button></li>
          {:else}
            <li class="set__empty">Blocking is on everywhere</li>
          {/each}
        </ul>
        <form class="set__add" onsubmit={addHost} novalidate>
          <label class="sr-only" for="allowIn">Site</label>
          <input id="allowIn" class="inp" class:is-err={hostError} bind:value={host} type="text" inputmode="url" autocomplete="off" spellcheck="false" placeholder="example.com" aria-describedby="allowErr" />
          <button class="btn" type="submit">Add</button>
        </form>
        <p class="set__err" id="allowErr" role="status">{hostError}</p>
        {#if canAddSite}
          <button class="btn btn--quiet" data-add-site onclick={() => send('settings.allow_add', { host: site })}>Add {site}</button>
        {/if}
      {:else if section === 'search'}
        <div class="set__row"><div class="set__l"><span class="set__label" id="lEngine">Search engine</span></div><div class="set__c">
          <select class="sel" data-sel="engine" aria-labelledby="lEngine" value={search} onchange={(e) => set('search', e.currentTarget.value)}>
            {#each engines as e (e.id)}<option value={e.id} selected={search === e.id}>{e.name}</option>{/each}
          </select></div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lThrow">New throws go to</span></div><div class="set__c">
          <select class="sel" data-sel="throw_to" aria-labelledby="lThrow" onchange={(e) => set('throw_to', e.currentTarget.value)}>
            <option value="0" selected={throwTo === 0}>Unsorted</option>
            {#each collections as c (c.id)}<option value={String(c.id)} selected={throwTo === c.id}>{c.name}</option>{/each}
          </select></div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lFavs">Favorites in command bar</span></div><div class="set__c">{@render toggle('lFavs', favInBar, 'fav_in_bar')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lPredict">Open likely sites early</span><span class="set__hint">A site you visit often starts loading as you type it</span></div><div class="set__c">{@render toggle('lPredict', predict, 'predict')}</div></div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lImport">Import bookmarks</span></div><div class="set__c">
          <button class="btn" data-import-btn="chrome" disabled={!foundBrowser('chrome')} onclick={() => importFrom('chrome')}>Chrome</button>
          <button class="btn" data-import-btn="firefox" disabled={!foundBrowser('firefox')} onclick={() => importFrom('firefox')}>Firefox</button></div></div>
        <div class="set__subs" aria-live="polite">
          {#if scanned && browsers.length === 0}<p class="set__hint" data-imports="none">No Chrome or Firefox bookmarks found.</p>{/if}
          {#each browsers as b (b.id)}
            <p class="set__hint" data-import={b.id}>{#each b.profiles as p}<span class="imp__p">{b.name}, {p.name}: {p.broken ? "can't read this one" : `${p.count} bookmark${p.count === 1 ? '' : 's'}`}</span>{' '}{/each}</p>
          {/each}
          {#each ['chrome', 'firefox'] as id (id)}
            {#if notes[`import-${id}`]}<p class="set__hint set__hint--note" role="status" data-note={`import-${id}`}>{notes[`import-${id}`]}</p>{/if}
          {/each}
        </div>
        <div class="set__row"><div class="set__l"><span class="set__label" id="lCount">Shelf shows last</span></div><div class="set__c">{@render segment('Shelf shows last', 'lCount', COUNTS, String(shelfCount), 'data-count', 'shelf_count')}</div></div>
      {:else if section === 'privacy'}
        <h2 class="set__h2 set__h2--first" id="lClear">Clear browsing data</h2>
        <div class="set__checks" role="group" aria-labelledby="lClear">
          {#each CLEARS as [k, name] (k)}
            <label class="chk"><input type="checkbox" data-chk={k} bind:checked={picked[k]} /><span>{name}</span></label>
          {/each}
        </div>
        {#if confirming}
          <div class="set__confirm" role="alertdialog" aria-labelledby="cfT">
            <p id="cfT">Clear {pickedList.join(', ')}? This can’t be undone.</p>
            <div class="set__btns"><button class="btn btn--danger" data-confirm onclick={clearNow}>Clear {pickedList.join(', ')}</button><button class="btn btn--text" data-cancel onclick={() => (confirming = false)}>Cancel</button></div>
          </div>
        {:else}
          <div class="set__clearrow"><button class="btn" data-clear disabled={pickedList.length === 0} onclick={() => { confirming = true; cleared = ''; }}>Clear…</button><span class="set__done" role="status" data-note="cleared">{cleared}</span></div>
        {/if}
        <h2 class="set__h2">Keyboard shortcuts</h2>
        <dl class="keys">
          {#each KEYS as [k, what] (k)}<div><dt><kbd>{k}</kbd></dt><dd>{what}</dd></div>{/each}
        </dl>
      {:else if section === 'vault'}
        {#if !vaultOn}
          <p class="set__hint">{WINDOWS ? 'Rimba Vault is not in the Windows version yet.' : 'Rimba Vault is turned off. Turn it on in Extensions; it starts with Rimba.'}</p>
        {:else}
          <div class="set__row"><div class="set__l"><span class="set__label">Status</span></div><div class="set__c"><span class="set__num" data-vault-status>{!vault.read ? 'Checking…' : !vault.signedIn ? 'Signed out' : `${vault.locked ? 'Locked' : 'Unlocked'}${vault.email ? ' · ' + vault.email : ''}`}</span></div></div>
          <div class="set__row"><div class="set__l"><span class="set__label">Your passwords</span><span class="set__hint">Sign in, fill, save and look up logins. Also from the key in the address bar.</span></div><div class="set__c"><button class="btn" data-vault-open onclick={() => send('vault.open', { view: 'vault' })}>Open Rimba Vault</button></div></div>
          <div class="set__row"><div class="set__l"><span class="set__label">New password</span></div><div class="set__c"><button class="btn" data-vault-generate onclick={() => send('vault.open', { view: 'generator' })}>Generate password</button></div></div>
          {#if vault.signedIn && !vault.locked}
            <div class="set__row"><div class="set__l"><span class="set__label">Lock</span><span class="set__hint">Your master password is asked again.</span></div><div class="set__c"><button class="btn" data-vault-lock onclick={vaultLock}>Lock now</button><span class="set__done" role="status">{vaultNote}</span></div></div>
          {/if}
          <div class="set__row"><div class="set__l"><span class="set__label" id="lFill">Fill suggestions in pages</span><span class="set__hint">A Rimba Vault menu on login fields.</span></div><div class="set__c">{@render vaultToggle()}</div></div>
          <div class="set__row"><div class="set__l"><span class="set__label" id="lStore">Where your vault is kept</span><span class="set__hint">{storageHint}</span></div><div class="set__c">
            <div class="seg" role="radiogroup" aria-labelledby="lStore">
              <button class="seg__b" role="radio" aria-checked={storage === 'cloud'} data-store="cloud" onclick={() => set('vault_storage', 'cloud')}>Cloud</button>
              <button class="seg__b" role="radio" aria-checked={storage === 'local'} data-store="local" disabled={!localAvailable} title={localAvailable ? 'On this PC only' : 'Not in this build'} onclick={() => set('vault_storage', 'local')}>Local</button>
            </div>
          </div></div>
          <p class="set__hint" data-store-note>Switching signs you in again on the other side; nothing is deleted. To move your logins, export them in Rimba Vault (Settings → Export vault) and import them on the other side.</p>
          {#if storage === 'local'}
            <div class="set__row"><div class="set__l"><span class="set__label">Local vault</span><span class="set__hint" data-local-status>{localRunning ? 'Running on this PC' : 'Starting…'}{localUsers > 0 ? '' : signupOpen ? ' · create your account in Rimba Vault (open for 15 minutes)' : ' · sign-up is closed'}</span></div><div class="set__c">{#if localUsers === 0 && !signupOpen}<button class="btn" data-vault-signup onclick={() => send('vault.signup')}>Allow sign-up for 15 minutes</button>{/if}</div></div>
            <div class="set__row"><div class="set__l"><span class="set__label">Backup</span><span class="set__hint" class:set__warn={backupDue} data-backup>{backupDue ? `${backupText}: back up now, it is your only copy` : backupText}</span></div><div class="set__c"><button class="btn" data-vault-export disabled={localUsers === 0} onclick={() => send('vault.export')}>Export backup…</button></div></div>
          {/if}
          <p class="set__credit">Rimba Vault is <a href="https://bitwarden.com" onclick={(e) => { e.preventDefault(); send('tab.open', { url: 'https://github.com/bitwarden/clients' }); }}>Bitwarden</a>’s open-source browser extension (GPL-3.0), built in. Bitwarden is a trademark of Bitwarden Inc.</p>
        {/if}
      {:else if section === 'extensions'}
        {#each extensions as e (e.key)}
          <div class="set__row"><div class="set__l"><span class="set__label" id={`lExt-${e.key}`}>{e.name}</span><span class="set__hint">{e.version}{e.builtin ? ' · built in' : ''}</span></div><div class="set__c"><button class="sw" role="switch" aria-checked={e.on} aria-labelledby={`lExt-${e.key}`} data-ext={e.key} onclick={() => send('ext.set', { key: e.key, on: e.on ? '0' : '1' })}><span class="sw__k"></span></button></div></div>
        {:else}
          <p class="set__hint">No extensions.</p>
        {/each}
        <p class="set__hint">Turning one on or off takes effect when Rimba starts again. Add your own by putting its unpacked folder in {WINDOWS ? '%LOCALAPPDATA%\\Rimba\\extensions' : '~/.local/share/rimba/extensions'}.</p>
      {:else if section === 'about'}
        <div class="about">
          <RimbaMark size={72} />
          <div class="about__name"><span class="about__word">Rimba</span><span class="about__sub">Browser</span></div>
        </div>
        <div class="set__row"><div class="set__l"><span class="set__label">Version</span></div><div class="set__c"><span class="set__num" data-version>{update.version}</span></div></div>
        <div class="set__row"><div class="set__l"><span class="set__label">Updates</span><span class="set__hint" class:set__warn={update.state === 'error'} role="status" data-update={update.state}>{updateHint}</span>
          {#if update.state === 'downloading'}<span class="upd" aria-hidden="true"><span class="upd__on" style:transform={`scaleX(${update.percent / 100})`}></span></span>{/if}
        </div><div class="set__c"><button class="btn" data-update-go disabled={update.state === 'checking' || update.state === 'installing'} onclick={() => send(updateStep[1])}>{updateStep[0]}</button></div></div>
        <div class="set__row"><div class="set__l"><span class="set__label">Engine</span></div><div class="set__c"><span class="set__num">Chromium {ENGINE}</span></div></div>
      {:else}
        <div class="set__row set__row--col"><div class="set__l"><span class="set__label" id="lSleep">Put inactive tabs to sleep</span><span class="set__hint">A tab you have not looked at for this long frees its memory and reloads when you open it. Meetings and calls stay awake.</span></div><div class="set__c">{@render segment('Put inactive tabs to sleep', 'lSleep', SLEEPS, String(sleepMin), 'data-sleep', 'sleep_min')}</div></div>
      {/if}
    </section>
  </div>
</div>

<style>
  :global(html), :global(body) { background: var(--box-bg); }
  .settings { position: absolute; inset: 0; overflow-y: auto; overflow-x: hidden; scrollbar-width: none; background: var(--box-bg); color: var(--ink); outline: none; }
  .settings.fade-top { -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) 100%); mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) 100%); }
  .settings.fade-bottom { -webkit-mask-image: linear-gradient(to bottom, var(--mask-ink) 0, var(--mask-ink) calc(100% - 24px), transparent 100%); mask-image: linear-gradient(to bottom, var(--mask-ink) 0, var(--mask-ink) calc(100% - 24px), transparent 100%); }
  .settings.fade-top.fade-bottom { -webkit-mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) calc(100% - 24px), transparent 100%); mask-image: linear-gradient(to bottom, transparent 0, var(--mask-ink) 20px, var(--mask-ink) calc(100% - 24px), transparent 100%); }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .setpage { align-content: start; min-height: 100%; display: grid; grid-template-columns: 200px minmax(0, 620px); gap: var(--s-7); padding: var(--s-6) var(--s-6) var(--s-8); justify-content: center; }
  .set__nav { display: flex; flex-direction: column; gap: 2px; position: sticky; top: var(--s-6); align-self: start; }
  .set__nl { position: relative; display: flex; align-items: center; min-height: 40px; padding-inline: var(--s-4); border-radius: var(--r-control); color: var(--ink-2); text-align: start; }
  .set__nl[aria-current='page'] { color: var(--ink); background: var(--well); }
  .set__nl[aria-current='page']::before { content: ''; position: absolute; left: 6px; top: 12px; bottom: 12px; width: 2px; border-radius: 2px; background: var(--moss); }
  @media (hover: hover) and (pointer: fine) { .set__nl:not([aria-current]):hover { color: var(--ink); background: var(--well); } }
  .set__main h1 { margin: 0 0 var(--s-5); font-family: var(--font-display); font-weight: var(--w-regular); font-size: 2.25rem; line-height: 1; letter-spacing: -0.01em; }
  .set__h2 { margin: var(--s-6) 0 var(--s-2); font-size: var(--text-ui); font-weight: var(--w-bold); color: var(--ink); }
  .set__h2--first { margin-top: 0; }
  .set__warn { color: var(--wc-close); font-weight: var(--w-bold); }
  .set__credit { margin-top: var(--s-5); font-size: 0.8125rem; color: var(--ink-3); }
  .set__credit a { color: var(--ink-2); }
  .about { display: flex; align-items: center; gap: var(--s-4); padding-block: var(--s-2) var(--s-5); border-bottom: 1px solid var(--line); }
  .about__name { display: flex; flex-direction: column; gap: 6px; }
  .about__word { font-size: 2rem; line-height: 1; font-weight: 700; letter-spacing: -0.02em; color: var(--ink); }
  .about__sub { font-size: 0.75rem; letter-spacing: 0.32em; text-transform: uppercase; color: var(--ink-3); }
  .upd { display: block; height: 4px; margin-top: var(--s-1); border-radius: var(--r-pill); background: var(--control-line); overflow: hidden; }
  .upd__on { display: block; height: 100%; background: var(--moss); transform-origin: left; transition: transform 160ms linear; }
  .set__row { display: flex; align-items: center; justify-content: space-between; gap: var(--s-5); min-height: 56px; padding-block: var(--s-2); border-bottom: 1px solid var(--line); }
  .set__row--col { flex-direction: column; align-items: flex-start; padding-block: var(--s-4); }
  .set__l { display: grid; gap: 2px; min-width: 0; }
  .set__label { font-size: var(--text-body); }
  .set__hint { font-size: var(--text-label); color: var(--ink-2); }
  .set__c { flex-shrink: 0; display: flex; align-items: center; gap: var(--s-2); }
  .set__subs { display: grid; gap: 2px; padding-block: var(--s-2); }
  .set__subs:empty { display: none; }
  .set__hint--note { color: var(--moss-ink); }
  .imp__p + .imp__p::before { content: ' · '; }
  .set__num { font-variant-numeric: tabular-nums; color: var(--ink-2); font-size: var(--text-body); }
  .seg { display: inline-flex; padding: 3px; border-radius: var(--r-control); background: var(--well); gap: 2px; }
  .seg__b { min-height: 34px; padding-inline: var(--s-3); border-radius: 7px; color: var(--ink-2); font-size: var(--text-ui); white-space: nowrap; }
  .seg__b[aria-checked='true'] { background: var(--chip); color: var(--ink); box-shadow: var(--sh-small); }
  .seg__b:focus-visible { outline-offset: 0; }
  @media (hover: hover) and (pointer: fine) { .seg__b[aria-checked='false']:hover { color: var(--ink); } }
  .sw { position: relative; width: 40px; height: 24px; border-radius: var(--r-pill); background: var(--control-line); transition: background-color var(--t-hover) var(--ease-out); flex-shrink: 0; }
  .sw::after { content: ''; position: absolute; inset: -10px -2px; }
  .sw__k { position: absolute; top: 3px; left: 3px; width: 18px; height: 18px; border-radius: var(--r-pill); background: var(--chip); box-shadow: var(--sh-small); transition: transform 160ms var(--ease-out); }
  .sw[aria-checked='true'] { background: var(--moss); }
  .sw[aria-checked='true'] .sw__k { transform: translateX(16px); background: var(--on-moss); }
  .sw:disabled { opacity: 0.45; cursor: not-allowed; }
  .sel { min-height: 40px; min-width: 180px; padding-inline: var(--s-3); border-radius: var(--r-control); border: 1px solid var(--control-line); background: var(--chip); color: var(--ink); font-size: var(--text-ui); }
  .inp { flex: 1; min-width: 0; min-height: var(--target); padding-inline: var(--s-3); border-radius: var(--r-control); border: 1px solid var(--control-line); background: var(--chip); color: var(--ink); font-size: var(--text-body); user-select: text; -webkit-user-select: text; }
  .inp.is-err { border-color: var(--wc-close); }
  .inp::placeholder { color: var(--ink-3); }
  .set__add { display: flex; gap: var(--s-2); margin-top: var(--s-3); max-width: 420px; }
  .set__err { min-height: 20px; margin: var(--s-1) 0 0; font-size: var(--text-label); color: var(--ink); }
  .set__err:not(:empty)::before { content: '! '; font-weight: var(--w-bold); color: var(--wc-close); }
  .set__list { list-style: none; margin: 0; padding: 0; }
  .set__list li { display: flex; align-items: center; justify-content: space-between; min-height: 48px; border-bottom: 1px solid var(--line); gap: var(--s-3); }
  .set__empty { color: var(--ink-2); }
  .set__checks { display: flex; gap: var(--s-5); flex-wrap: wrap; margin-bottom: var(--s-3); }
  .chk { display: inline-flex; align-items: center; gap: var(--s-2); min-height: var(--target); cursor: pointer; }
  .chk input { width: 18px; height: 18px; accent-color: var(--moss); margin: 0; }
  .set__clearrow { display: flex; align-items: center; gap: var(--s-4); }
  .set__done { color: var(--ink-2); font-size: var(--text-ui); }
  .set__confirm { padding: var(--s-4); border-radius: var(--r-control); background: var(--well); }
  .set__confirm p { margin: 0 0 var(--s-3); }
  .set__btns { display: flex; gap: var(--s-2); align-items: center; }
  .btn { display: inline-flex; align-items: center; justify-content: center; min-height: 40px; padding-inline: var(--s-4); border-radius: var(--r-control); background: var(--chip); color: var(--ink); box-shadow: inset 0 0 0 1px var(--control-line); white-space: nowrap; }
  .btn:hover:not(:disabled) { background: var(--well); }
  .btn:active:not(:disabled) { transform: scale(.97); transition: transform var(--t-press) var(--ease-out); }
  .btn:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn--text { background: none; box-shadow: none; color: var(--ink-2); min-height: 36px; padding-inline: var(--s-3); }
  .btn--text:hover:not(:disabled) { color: var(--ink); background: var(--well); }
  .btn--quiet { margin-top: var(--s-2); box-shadow: none; background: var(--well); }
  .btn--danger { background: var(--wc-close); color: var(--on-wc-close); font-weight: var(--w-bold); box-shadow: none; }
  .btn--danger:hover:not(:disabled) { background: var(--wc-close); opacity: 0.9; }
  .keys { margin: 0; display: grid; gap: 0; }
  .keys div { display: flex; justify-content: space-between; min-height: 40px; align-items: center; border-bottom: 1px solid var(--line); gap: var(--s-4); }
  .keys dd { margin: 0; color: var(--ink-2); }
  kbd { font-family: var(--font-ui); font-size: var(--text-label); padding: 2px 6px; border-radius: 6px; border: 1px solid var(--control-line); color: var(--ink); white-space: nowrap; }
  @media (max-width: 72rem) {
    .setpage { grid-template-columns: minmax(0, 620px); gap: var(--s-5); padding-inline: var(--s-5); }
    .set__nav { flex-direction: row; flex-wrap: wrap; position: static; }
  }
</style>
