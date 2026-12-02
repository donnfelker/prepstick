<script lang="ts">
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
    <span class="dot" aria-hidden="true"></span>
    <span>Local · No internet</span>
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
    gap: 0.6em;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--ok);
    border-radius: var(--radius);
    padding: 0 0.85em;
    min-height: 36px;
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .badge:hover {
    border-color: var(--line-strong);
  }
  .dot {
    width: 8px;
    height: 8px;
    background: var(--ok);
    flex: none;
  }
  .pop {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: min(300px, 80vw);
    background: var(--panel);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    padding: 0.8rem 1rem;
    font-size: 15px;
    z-index: 50;
  }
  @media (max-width: 760px) {
    .badge {
      padding: 0 0.6em;
    }
  }
</style>
