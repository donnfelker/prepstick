<script lang="ts">
  import Icon from './Icon.svelte';
  let open = $state(false);
  let root: HTMLElement;

  function onWindowClick(e: MouseEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }
  function onKey(e: KeyboardEvent) {
    if (open && e.key === 'Escape') open = false;
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onKey} />

<span class="wrap" bind:this={root}>
  <button
    type="button"
    class="badge"
    aria-expanded={open}
    aria-controls="offline-pop"
    title="Prep Stick makes no internet connections. Your chats stay on the stick."
    onclick={() => (open = !open)}
  >
    <Icon name="shield" size={16} />
    <span>Offline</span>
  </button>
  {#if open}
    <div id="offline-pop" class="pop" role="status">
      Prep Stick makes no internet connections. Your chats stay on the stick.
    </div>
  {/if}
</span>

<style>
  .wrap {
    position: relative;
    display: inline-flex;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 0.35em;
    border: 1px solid var(--accent);
    background: var(--accent-soft);
    color: var(--text);
    border-radius: 999px;
    padding: 0.2em 0.75em;
    font-size: 0.85rem;
    font-weight: 600;
    min-height: 32px;
  }
  .badge :global(svg) {
    color: var(--accent);
  }
  .pop {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    width: min(280px, 80vw);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--shadow);
    padding: 0.7rem 0.9rem;
    font-size: 0.9rem;
    z-index: 50;
  }
</style>
