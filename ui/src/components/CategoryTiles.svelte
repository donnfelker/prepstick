<script lang="ts">
  // A pack's categories as large tap targets with counts, plus "All A to Z".
  import { countLabel } from '../lib/browse';
  import { browseHref } from '../lib/links';
  import type { BrowsePack } from '../lib/types';

  let { pack, collapseAfter = 0 }: { pack: BrowsePack; collapseAfter?: number } = $props();
  let expanded = $state(false);

  // A pack whose only category is "Other" has nothing to group by.
  const real = $derived(pack.categories.filter((c) => c.name !== 'Other' || pack.categories.length > 1));
  const grouped = $derived(real.length > 0 && !(real.length === 1 && real[0].name === 'Other'));
  const shown = $derived(collapseAfter > 0 && !expanded ? real.slice(0, collapseAfter) : real);
</script>

<ul class="tiles">
  {#if grouped}
    {#each shown as c (c.name)}
      <li>
        <a class="tile" href={browseHref({ pack: pack.id, category: c.name })}>
          <span class="name">{c.name}</span>
          <span class="n">{countLabel(c.article_count)}</span>
        </a>
      </li>
    {/each}
  {/if}
  <li>
    <a class="tile all" href={browseHref({ pack: pack.id, all: true })}>
      <span class="name">All {pack.name} A to Z</span>
      <span class="n">{countLabel(pack.article_count)}</span>
    </a>
  </li>
</ul>
{#if grouped && collapseAfter > 0 && real.length > collapseAfter}
  <button type="button" class="btn small more" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
    {expanded ? 'Show fewer topics' : `Show all ${real.length} topics`}
  </button>
{/if}

<style>
  .tiles {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 0.5rem;
  }
  .tile {
    display: flex;
    flex-direction: column;
    justify-content: center;
    min-height: 64px;
    height: 100%;
    padding: 0.6rem 0.85rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--text);
    text-decoration: none;
  }
  .tile:hover {
    background: var(--surface-2);
    border-color: var(--accent);
  }
  .name {
    font-weight: 650;
    font-size: 1.05rem;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }
  .n {
    font-size: 0.85rem;
    color: var(--text-muted);
  }
  .all {
    border-style: dashed;
  }
  .more {
    margin-top: 0.5rem;
  }
  @media (max-width: 480px) {
    .tiles {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
