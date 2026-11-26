<script lang="ts">
  import Sidebar from './lib/Sidebar.svelte';
  import DropZone from './lib/DropZone.svelte';
  import CommandBar from './lib/CommandBar.svelte';
  import Toast from './lib/Toast.svelte';

  // One bundle, four overlay views: Rimba opens rimba://ui/index.html#sidebar, #dropzone, #cmdbar or #toast.
  const route = location.hash.replace('#', '');
</script>

{#if route === 'dropzone'}
  <DropZone />
{:else if route === 'cmdbar'}
  <CommandBar />
{:else if route === 'toast'}
  <Toast />
{:else}
  <Sidebar />
{/if}
