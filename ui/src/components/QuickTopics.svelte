<script lang="ts">
  // Big buttons for common needs. The list lives in lib/quickTopics.json.
  // `filter` is the library search text: only the topics that match it show.
  import { categoryLookup } from '../lib/browse';
  import { library } from '../lib/library.svelte';
  import { browseHref, searchHref } from '../lib/links';
  import { matchTopics, topicTarget } from '../lib/quickTopics';

  let { onsearch, filter = '' }: { onsearch?: (q: string) => void; filter?: string } = $props();

  const cats = $derived(categoryLookup(library.index));
  const items = $derived(
    matchTopics(filter).map((t) => {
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

{#if items.length > 0}
  <section class="quick" aria-labelledby="quick-title">
    <h2 id="quick-title">Quick topics</h2>
    <ul>
      {#each items as it (it.label)}
        <li><a class="topic" href={it.href} onclick={(e) => click(e, it)}>{it.label}</a></li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .quick {
    margin: 1.4rem 0 0.75rem;
  }
  h2 {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.16em;
    color: var(--dim);
    margin: 0 0 0.6rem;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    border-top: 1px solid var(--line);
    border-left: 1px solid var(--line);
  }
  li {
    display: flex;
  }
  .topic {
    flex: 1;
    display: flex;
    align-items: center;
    min-height: 56px;
    padding: 0.6rem 0.9rem;
    border-right: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    font-family: var(--display);
    font-weight: 600;
    font-size: 18px;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    text-decoration: none;
    line-height: 1.15;
  }
  .topic:hover {
    background: var(--panel);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  @media (max-width: 480px) {
    ul {
      grid-template-columns: repeat(2, 1fr);
    }
    .topic {
      min-height: 52px;
      font-size: 17px;
    }
  }
</style>
