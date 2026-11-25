<script lang="ts">
  import Sidebar from './lib/Sidebar.svelte';
  import DropZone from './lib/DropZone.svelte';
  import CommandBar from './lib/CommandBar.svelte';

  // One bundle, three overlay views: Rimba opens rimba://ui/index.html#sidebar, #dropzone or #cmdbar.
  const route = location.hash.replace('#', '');
</script>

{#if route === 'dropzone'}
  <DropZone />
{:else if route === 'cmdbar'}
  <CommandBar />
{:else}
  <Sidebar />
{/if}
