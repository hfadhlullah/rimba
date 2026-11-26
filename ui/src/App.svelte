<script lang="ts">
  import Sidebar from './lib/Sidebar.svelte';
  import DropZone from './lib/DropZone.svelte';
  import CommandBar from './lib/CommandBar.svelte';
  import Toast from './lib/Toast.svelte';
  import Hint from './lib/Hint.svelte';
  import BoxPage from './lib/BoxPage.svelte';

  // One bundle, six overlay views: Rimba opens rimba://ui/index.html#sidebar, #dropzone, #cmdbar, #toast, #hint or #box.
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
{:else}
  <Sidebar />
{/if}
