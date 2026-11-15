<script lang="ts">
  // Library › Pack › Category › Letter. The last item is the current page.
  let { items }: { items: { label: string; href?: string }[] } = $props();
</script>

<nav class="crumbs no-print" aria-label="Breadcrumb">
  <ol>
    {#each items as it, i (i)}
      <li>
        {#if it.href && i < items.length - 1}
          <a href={it.href}>{it.label}</a>
        {:else}
          <span aria-current={i === items.length - 1 ? 'page' : undefined}>{it.label}</span>
        {/if}
      </li>
    {/each}
  </ol>
</nav>

<style>
  ol {
    list-style: none;
    margin: 0 0 0.6rem;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.2rem;
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.2rem;
    min-width: 0;
  }
  li + li::before {
    content: '//';
    color: var(--dim);
    padding: 0 0.25rem;
  }
  a,
  span {
    padding: 0.2rem 0.1rem;
    overflow-wrap: anywhere;
  }
  a {
    color: var(--muted);
    text-decoration: none;
  }
  a:hover {
    color: var(--text);
  }
  span[aria-current] {
    color: var(--text);
    font-weight: 500;
  }
</style>
