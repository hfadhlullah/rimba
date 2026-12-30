<script lang="ts">
  import { onMount } from 'svelte';
  import { send } from './bridge';

  // A name typed in place, in the sidebar (a tab's, a space's). Enter or leaving the field keeps
  // it, Esc puts the old one back. While it is there the sidebar stays out and has the keyboard.
  let { value, label, placeholder = '', ondone }: { value: string; label: string; placeholder?: string; ondone: (name: string | null) => void } = $props();

  let input: HTMLInputElement | undefined = $state();
  // svelte-ignore state_referenced_locally
  let text = $state(value);
  let over = false;

  function end(name: string | null) {
    if (over) return;
    over = true;
    ondone(name);
  }

  onMount(() => {
    send('sidebar.edit', { on: '1' });
    input?.focus();
    input?.select();
    return () => {
      over = true;
      send('sidebar.edit', { on: '0' });
    };
  });
</script>

<input
  bind:this={input}
  bind:value={text}
  class="name"
  aria-label={label}
  {placeholder}
  maxlength="60"
  spellcheck="false"
  onblur={() => end(text)}
  onkeydown={(e) => {
    e.stopPropagation();
    if (e.key === 'Enter') end(text);
    else if (e.key === 'Escape') end(null);
  }}
/>

<style>
  .name {
    width: 100%;
    min-width: 0;
    border: 0;
    padding: 0;
    background: none;
    outline: none;
    font: inherit;
    color: var(--ink);
    user-select: text;
    -webkit-user-select: text;
  }
  .name::placeholder { color: var(--ink-3); }
  .name::selection { background: var(--selection); }
</style>
