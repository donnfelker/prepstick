<script lang="ts">
  // Big buttons for common needs. The list lives in lib/quickTopics.ts.
  import { categoryLookup } from '../lib/browse';
  import { library } from '../lib/library.svelte';
  import { browseHref, searchHref } from '../lib/links';
  import { QUICK_TOPICS, topicTarget } from '../lib/quickTopics';

  let { onsearch }: { onsearch?: (q: string) => void } = $props();

  const cats = $derived(categoryLookup(library.index));
  const items = $derived(
    QUICK_TOPICS.map((t) => {
      const target = topicTarget(t, cats);
      return {
        label: t.label,
        target,
        href: target.kind === 'category' ? browseHref({ pack: target.pack, category: target.category }) : searchHref(target.q),
      };
    }),
  );

  function click(e: MouseEvent, it: (typeof items)[number]) {
    if (it.target.kind === 'search' && onsearch) {
      e.preventDefault();
      onsearch(it.target.q);
    }
  }
</script>

<section class="quick" aria-labelledby="quick-title">
  <h2 id="quick-title">Quick topics</h2>
  <ul>
    {#each items as it (it.label)}
      <li><a class="topic" href={it.href} onclick={(e) => click(e, it)}>{it.label}</a></li>
    {/each}
  </ul>
</section>

<style>
  .quick {
    margin: 1.1rem 0 0.5rem;
  }
  h2 {
    font-size: 1rem;
    margin: 0 0 0.5rem;
    color: var(--text-muted);
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 0.5rem;
  }
  .topic {
    display: flex;
    align-items: center;
    justify-content: center;
    text-align: center;
    min-height: 56px;
    padding: 0.5rem 0.75rem;
    border-radius: 10px;
    border: 2px solid var(--accent);
    background: var(--accent-soft);
    color: var(--text);
    font-weight: 650;
    font-size: 1.02rem;
    text-decoration: none;
    line-height: 1.2;
  }
  .topic:hover {
    background: var(--surface-2);
  }
  @media (max-width: 480px) {
    ul {
      grid-template-columns: repeat(2, 1fr);
    }
    .topic {
      min-height: 52px;
      font-size: 0.98rem;
    }
  }
</style>
