<script lang="ts">
  import Sidebar from './lib/Sidebar.svelte';
  import DropZone from './lib/DropZone.svelte';

  // One bundle, two overlay views: Rimba opens rimba://ui/index.html#sidebar or #dropzone.
  const route = location.hash.replace('#', '');
</script>

{#if route === 'dropzone'}
  <DropZone />
{:else}
  <Sidebar />
{/if}
