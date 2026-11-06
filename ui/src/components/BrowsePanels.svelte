<script lang="ts">
  // Library start page: every pack with its categories, then "My documents".
  import { DOCUMENTS_LABEL, DOCUMENTS_PACK, countLabel } from '../lib/browse';
  import { library } from '../lib/library.svelte';
  import { browseHref } from '../lib/links';
  import CategoryTiles from './CategoryTiles.svelte';

  const index = $derived(library.index);
  // With several packs, keep each one short until asked.
  const collapse = $derived((index?.packs.length ?? 0) > 1 ? 8 : 24);
</script>

<section class="browse" aria-labelledby="browse-title">
  <h2 id="browse-title">Browse everything</h2>
  {#if library.error && !index}
    <p class="error-box" role="alert">{library.error}</p>
  {:else if !index}
    <p class="muted" role="status">Loading the library index...</p>
  {:else}
    {#if index.packs.length === 0}
      <p class="muted">No library packs were found on the stick.</p>
    {/if}
    {#each index.packs as p (p.id)}
      <div class="pack">
        <h3>
          <a href={browseHref({ pack: p.id })}>{p.name}</a>
          <span class="muted sub">{countLabel(p.article_count)} · built {p.date}</span>
        </h3>
        <CategoryTiles pack={p} collapseAfter={collapse} />
      </div>
    {/each}
    <div class="pack">
      <h3>
        <a href={browseHref({ pack: DOCUMENTS_PACK })}>{DOCUMENTS_LABEL}</a>
        <span class="muted sub">{countLabel(index.documents.count, 'file')} you added</span>
      </h3>
      <ul class="docs">
        <li>
          <a class="tile" href={browseHref({ pack: DOCUMENTS_PACK })}>
            <span class="name">{DOCUMENTS_LABEL} A to Z</span>
            <span class="n">{countLabel(index.documents.count, 'file')}</span>
          </a>
        </li>
        <li>
          <a class="tile add" href="#/documents">
            <span class="name">Add or remove files</span>
            <span class="n">PDF, .txt, and .md</span>
          </a>
        </li>
      </ul>
    </div>
  {/if}
</section>

<style>
  .browse {
    margin-top: 1.5rem;
  }
  h2 {
    font-size: 1.25rem;
    margin: 0 0 0.25rem;
  }
  .pack {
    margin-top: 1rem;
  }
  h3 {
    font-size: 1.1rem;
    margin: 0 0 0.5rem;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.25rem 0.6rem;
  }
  .sub {
    font-size: 0.88rem;
    font-weight: 400;
  }
  .docs {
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
  .tile.add {
    border-style: dashed;
  }
  .name {
    font-weight: 650;
    font-size: 1.05rem;
  }
  .n {
    font-size: 0.85rem;
    color: var(--text-muted);
  }
  @media (max-width: 480px) {
    .docs {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
