<script lang="ts">
  import Sidebar from './lib/Sidebar.svelte';
  import DropZone from './lib/DropZone.svelte';
  import CommandBar from './lib/CommandBar.svelte';
  import Toast from './lib/Toast.svelte';
  import Hint from './lib/Hint.svelte';
  import BoxPage from './lib/BoxPage.svelte';
  import SettingsPage from './lib/SettingsPage.svelte';
  import Flyer from './lib/Flyer.svelte';
  import PageMenu from './lib/PageMenu.svelte';
  import Switcher from './lib/Switcher.svelte';

  // One bundle, ten overlay views: Rimba opens rimba://ui/index.html#sidebar, #dropzone, #cmdbar, #toast, #hint, #box, #settings, #flyer, #menu or #switcher.
  const route = location.hash.replace('#', '');
</script>

{#if route === 'dropzone'}
  <DropZone />
{:else if route === 'cmdbar'}
  <CommandBar />
{:else if route === 'toast'}
  <Toast />
{:else if route === 'hint'}
  <Hint />
{:else if route === 'box'}
  <BoxPage />
{:else if route === 'settings'}
  <SettingsPage />
{:else if route === 'flyer'}
  <Flyer />
{:else if route === 'menu'}
  <PageMenu />
{:else if route === 'switcher'}
  <Switcher />
{:else}
  <Sidebar />
{/if}
