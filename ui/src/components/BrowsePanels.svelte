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
    font-size: 1.6rem;
    margin: 0 0 0.25rem;
  }
  .pack {
    margin-top: 1rem;
  }
  h3 {
    font-size: 1.3rem;
    margin: 0 0 0.6rem;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.25rem 0.6rem;
  }
  .sub {
    font-family: var(--mono);
    font-size: 11.5px;
    font-weight: 400;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .docs {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    border-top: 1px solid var(--line-strong);
    border-left: 1px solid var(--line);
  }
  .docs > li {
    border-right: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
  }
  .tile {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 0.3rem;
    min-height: 80px;
    height: 100%;
    padding: 0.8rem 1rem;
    color: var(--text);
    text-decoration: none;
  }
  .tile:hover {
    background: var(--panel);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .tile.add .name {
    color: var(--muted);
  }
  .name {
    font-family: var(--display);
    font-weight: 700;
    font-size: 1.25rem;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    line-height: 1.1;
  }
  .n {
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }
  @media (max-width: 480px) {
    .docs {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
