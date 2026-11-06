<script lang="ts">
  import { api, isAbort } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { readerHref } from '../lib/links';
  import type { SearchHit } from '../lib/types';
  import Icon from '../components/Icon.svelte';

  let { q = '' }: { q?: string } = $props();
  let query = $state('');
  let hits = $state<SearchHit[]>([]);
  let searched = $state('');
  let loading = $state(false);
  let error = $state<string | null>(null);
  let controller: AbortController | null = null;

  const packs = $derived(app.status?.library.packs ?? []);

  $effect(() => {
    query = q;
    if (q.trim()) void run(q);
  });

  async function run(text: string) {
    controller?.abort();
    controller = new AbortController();
    loading = true;
    error = null;
    try {
      hits = await api.search(text.trim(), 20, controller.signal);
      searched = text.trim();
    } catch (e) {
      if (!isAbort(e)) error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  function submit(e: Event) {
    e.preventDefault();
    const t = query.trim();
    if (!t) return;
    const hash = `#/library?q=${encodeURIComponent(t)}`;
    if (location.hash === hash) void run(t);
    else location.hash = hash;
  }

  function packName(h: SearchHit): string {
    if (h.origin === 'documents') return 'Your documents';
    return packs.find((p) => p.id === h.pack)?.name ?? h.pack ?? 'Library';
  }
</script>

<div class="page">
  <h1>Library</h1>
  <form class="search" role="search" onsubmit={submit}>
    <label for="lib-q" class="visually-hidden">Search the library</label>
    <input id="lib-q" type="search" bind:value={query} placeholder="Search the library, for example: water storage" autocomplete="off" />
    <button type="submit" class="btn primary"><Icon name="search" size={16} /> Search</button>
  </form>

  {#if app.status?.library.available === false}
    <p class="error-box" role="alert">
      The library on the stick could not be opened{app.status.library.error ? `: ${app.status.library.error}` : '.'}
    </p>
  {/if}
  {#if error}<p class="error-box" role="alert">{error}</p>{/if}
  <div aria-live="polite">
    {#if loading}
      <p class="muted">Searching...</p>
    {:else if searched}
      <p class="muted count">
        {hits.length === 0 ? `No results for "${searched}". Try fewer or different words.` : `${hits.length} results for "${searched}"`}
      </p>
    {/if}
  </div>

  {#if hits.length > 0}
    <ol class="results">
      {#each hits as h, i (h.article_id + ':' + h.passage + ':' + i)}
        <li class="card">
          <a class="title" href={readerHref(h.article_id, h.passage)}>{h.title}</a>
          <p class="snippet">{h.text}</p>
          <p class="meta">{packName(h)} · passage {h.passage + 1}</p>
        </li>
      {/each}
    </ol>
  {:else if !searched && !loading}
    <section class="packs">
      <h2>On this stick</h2>
      {#if packs.length === 0}
        <p class="muted">No library packs were found on the stick.</p>
      {:else}
        <ul>
          {#each packs as p (p.id)}
            <li>
              <strong>{p.name}</strong>
              <span class="muted">· {p.article_count.toLocaleString()} articles · built {p.date}</span>
            </li>
          {/each}
        </ul>
      {/if}
      <p class="muted">Your own files are searched too. Add them on the <a href="#/documents">Documents</a> page.</p>
    </section>
  {/if}
</div>

<style>
  .search {
    display: flex;
    gap: 0.5rem;
    margin-bottom: 1rem;
  }
  .search input {
    flex: 1;
    min-width: 0;
    min-height: 46px;
  }
  .search .btn {
    min-height: 46px;
  }
  .results {
    list-style: none;
    padding: 0;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }
  .title {
    font-weight: 600;
    font-size: 1.05rem;
  }
  .snippet {
    margin: 0.3rem 0;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .meta {
    margin: 0;
    font-size: 0.85rem;
    color: var(--text-muted);
  }
  .packs h2 {
    font-size: 1.1rem;
  }
  .count {
    margin-top: 0;
  }
</style>
