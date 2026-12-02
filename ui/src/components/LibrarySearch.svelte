<script lang="ts">
  // One search box for the whole library. Searches as you type; Enter opens the first
  // result; arrow keys move between results; Escape clears.
  import { tick } from 'svelte';
  import { api, isAbort } from '../lib/api';
  import { groupHits, highlightSegments, sourceLabel } from '../lib/browse';
  import { cacheSearch, library, searchCache } from '../lib/library.svelte';
  import { navigate } from '../lib/app.svelte';
  import { readerHref, searchHref } from '../lib/links';
  import type { SearchHit } from '../lib/types';
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  const DEBOUNCE_MS = 160;
  const LIMIT = 50;

  let {
    query = $bindable(''),
    noResults = $bindable(false),
    autofocus = false,
    children,
  }: { query?: string; noResults?: boolean; autofocus?: boolean; children?: Snippet } = $props();

  let hits = $state<SearchHit[]>([]);
  let searched = $state('');
  let loading = $state(false);
  let error = $state<string | null>(null);
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLOListElement>();
  let controller: AbortController | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const groups = $derived(groupHits(hits));
  const trimmed = $derived(query.trim());
  $effect(() => {
    noResults = !!searched && searched === trimmed && !loading && groups.length === 0;
  });

  // Run the search for the current text (debounced while typing).
  $effect(() => {
    const t = trimmed;
    clearTimeout(timer);
    if (!t) {
      controller?.abort();
      hits = [];
      searched = '';
      loading = false;
      error = null;
      return;
    }
    const cached = searchCache.get(t);
    if (cached) {
      controller?.abort();
      hits = cached;
      searched = t;
      loading = false;
      return;
    }
    loading = true;
    timer = setTimeout(() => void run(t), DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });

  // Keep the search in the address so Back from the reader returns to it.
  $effect(() => {
    const href = searchHref(trimmed);
    if (location.hash.startsWith('#/library') && !location.hash.startsWith('#/library/') && location.hash !== href) {
      history.replaceState(history.state, '', href);
    }
  });

  $effect(() => {
    if (autofocus) input?.focus();
  });

  async function run(t: string) {
    controller?.abort();
    const c = new AbortController();
    controller = c;
    error = null;
    try {
      const res = await api.search(t, LIMIT, c.signal);
      cacheSearch(t, res);
      if (trimmed === t) {
        hits = res;
        searched = t;
      }
    } catch (e) {
      if (!isAbort(e)) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (controller === c) loading = false;
    }
  }

  function links(): HTMLAnchorElement[] {
    return Array.from(list?.querySelectorAll<HTMLAnchorElement>('a.title') ?? []);
  }

  async function onInputKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      clearTimeout(timer);
      if (searched !== trimmed && trimmed) await run(trimmed);
      const first = groups[0];
      if (first) navigate(readerHref(first.hit.article_id, first.hit.passage));
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      await tick();
      links()[0]?.focus();
    } else if (e.key === 'Escape' && query) {
      e.preventDefault();
      query = '';
    }
  }

  function onListKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Escape') return;
    const all = links();
    const i = all.indexOf(document.activeElement as HTMLAnchorElement);
    if (i === -1) return;
    e.preventDefault();
    if (e.key === 'Escape') return input?.focus();
    const next = e.key === 'ArrowDown' ? i + 1 : i - 1;
    if (next < 0) input?.focus();
    else all[Math.min(next, all.length - 1)]?.focus();
  }

  function clear() {
    query = '';
    input?.focus();
  }
</script>

<div class="search" role="search">
  <label for="lib-q" class="visually-hidden">Search the library and your documents</label>
  <span class="icon" aria-hidden="true"><Icon name="search" size={20} /></span>
  <input
    id="lib-q"
    bind:this={input}
    type="search"
    bind:value={query}
    onkeydown={onInputKey}
    placeholder="Search everything on the stick"
    autocomplete="off"
    spellcheck="false"
    enterkeyhint="go"
    aria-controls="lib-results"
    aria-describedby="lib-q-help"
  />
  {#if query}
    <button type="button" class="icon-btn clear" aria-label="Clear search" onclick={clear}><Icon name="close" size={18} /></button>
  {/if}
</div>
<p id="lib-q-help" class="visually-hidden">Results update as you type. Press Enter to open the first result, or the down arrow to move through them.</p>

<!-- Between the box and the results: the quick topics that match. -->
{@render children?.()}

<div aria-live="polite" class="status">
  {#if error}
    <p class="error-box" role="alert">{error}</p>
  {:else if trimmed && loading && groups.length === 0}
    <p class="muted">Searching...</p>
  {:else if searched && !loading && groups.length === 0}
    <p class="muted">No results for "{searched}". Try fewer or different words, or browse the topics below.</p>
  {:else if searched && groups.length > 0}
    <p class="muted count">{groups.length === 1 ? '1 article' : `${groups.length} articles`} for "{searched}". Press Enter to open the first.</p>
  {/if}
</div>

{#if trimmed && groups.length > 0}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <ol class="results" id="lib-results" bind:this={list} onkeydown={onListKey} class:stale={loading}>
    {#each groups as g, i (g.hit.article_id)}
      <li class="result" class:first={i === 0}>
        <a class="title" href={readerHref(g.hit.article_id, g.hit.passage)}>{g.hit.title}</a>
        <p class="meta">
          <span class="src" class:doc={g.hit.origin === 'documents'}>{sourceLabel(g.hit.origin, g.hit.pack, library.index)}</span>
          {#if g.hit.category && g.hit.category !== 'Other'}<span aria-hidden="true">·</span> <span>{g.hit.category}</span>{/if}
          {#if g.more.length > 0}<span aria-hidden="true">·</span> <span>{g.more.length + 1} matching parts</span>{/if}
        </p>
        <p class="snippet">
          {#each highlightSegments(g.hit.text, searched) as s, j (j)}{#if s.hit}<mark>{s.text}</mark>{:else}{s.text}{/if}{/each}
        </p>
      </li>
    {/each}
  </ol>
{/if}

<style>
  .search {
    position: relative;
    display: flex;
    align-items: center;
  }
  .icon {
    position: absolute;
    left: 0.85rem;
    color: var(--text-muted);
    display: flex;
    pointer-events: none;
  }
  input {
    flex: 1;
    min-width: 0;
    min-height: 54px;
    font-size: 1.15rem;
    padding-left: 2.75rem;
    padding-right: 3rem;
    border-width: 1px;
    border-color: var(--line-strong);
    border-radius: var(--radius);
  }
  input:focus {
    border-color: var(--accent);
  }
  input::-webkit-search-cancel-button {
    display: none;
  }
  .clear {
    position: absolute;
    right: 0.4rem;
  }
  .status p {
    margin: 0.6rem 0 0;
  }
  .results {
    list-style: none;
    padding: 0;
    margin: 0.6rem 0 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .results.stale {
    opacity: 0.7;
  }
  .result {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.75rem 1rem;
  }
  .result.first {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .title {
    font-weight: 600;
    font-size: 1.1rem;
  }
  .meta {
    margin: 0.2rem 0 0;
    font-family: var(--mono);
    font-size: 11.5px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
    display: flex;
    flex-wrap: wrap;
    gap: 0.35em;
  }
  .src {
    font-weight: 500;
    color: var(--text);
  }
  .src.doc {
    color: var(--accent);
  }
  .snippet {
    margin: 0.3rem 0 0;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  mark {
    background: var(--highlight);
    color: inherit;
    border-radius: 0;
    padding: 0 0.1em;
  }
</style>
