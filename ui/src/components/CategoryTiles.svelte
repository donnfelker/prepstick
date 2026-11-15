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
    {#each shown as c, i (c.name)}
      <li>
        <a class="tile" href={browseHref({ pack: pack.id, category: c.name })}>
          <span class="num" aria-hidden="true">{String(i + 1).padStart(2, '0')}</span>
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
  /* Field Kit hairline grid: cells share 1px rules, no gaps or rounded cards. */
  .tiles {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    border-top: 1px solid var(--line-strong);
    border-left: 1px solid var(--line);
  }
  .tiles li {
    border-right: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
  }
  .tile {
    display: flex;
    flex-direction: column;
    justify-content: flex-start;
    gap: 0.35rem;
    min-height: 96px;
    height: 100%;
    padding: 0.9rem 1rem 1rem;
    color: var(--text);
    text-decoration: none;
  }
  .tile:hover {
    background: var(--panel);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .num {
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.1em;
    color: var(--accent);
  }
  .name {
    font-family: var(--display);
    font-weight: 700;
    font-size: 1.35rem;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    line-height: 1.1;
    overflow-wrap: anywhere;
  }
  .n {
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .all .name {
    color: var(--muted);
  }
  .more {
    margin-top: 0.75rem;
  }
  @media (max-width: 480px) {
    .tiles {
      grid-template-columns: 1fr 1fr;
    }
    .tile {
      min-height: 80px;
    }
  }
</style>
