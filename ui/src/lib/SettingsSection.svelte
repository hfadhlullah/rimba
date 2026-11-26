<script lang="ts">
  import type { Snippet } from 'svelte';

  // One section of the Settings page: a small heading with its icon, then its rows.
  let { title, icon, children }: { title: string; icon: Snippet; children: Snippet } = $props();
</script>

<section class="sec" aria-labelledby={`sec-${title}`}>
  <h2 class="sec__h" id={`sec-${title}`}>
    <span class="sec__ic" aria-hidden="true">{@render icon()}</span>
    {title}
  </h2>
  <div class="sec__body">{@render children()}</div>
</section>

<style>
  .sec { display: flex; flex-direction: column; gap: var(--s-3); break-inside: avoid; }
  .sec__h { display: flex; align-items: center; gap: var(--s-2); margin: 0; font-size: var(--text-body); font-weight: var(--w-bold); color: var(--ink); }
  .sec__ic { display: inline-flex; color: var(--ink-3); }
  .sec__body {
    display: flex;
    flex-direction: column;
    background: var(--chip);
    border-radius: var(--r-card);
    box-shadow: var(--sh-card), inset 0 0 0 1px var(--line);
    overflow: hidden;
  }
  /* Rows are separated by hairlines. */
  .sec__body > :global(* + *) { border-top: 1px solid var(--line); }
</style>
