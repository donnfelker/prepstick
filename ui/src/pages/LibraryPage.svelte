<script lang="ts">
  // #/library and #/library?q=..: one search box, quick topics, and the browse index.
  // Works with no chat model at all.
  import { onMount, tick } from 'svelte';
  import { library, rememberScroll, restoreScroll } from '../lib/library.svelte';
  import { app } from '../lib/app.svelte';
  import LibrarySearch from '../components/LibrarySearch.svelte';
  import QuickTopics from '../components/QuickTopics.svelte';
  import BrowsePanels from '../components/BrowsePanels.svelte';

  let { q = '', title = 'Library', intro = true }: { q?: string; title?: string; intro?: boolean } = $props();

  // svelte-ignore state_referenced_locally
  let query = $state(q);
  $effect(() => {
    query = q;
  });

  void library.load();

  let noResults = $state(false);
  const trimmed = $derived(query.trim());
  const showBrowse = $derived(trimmed === '' || noResults);

  // Clicking "Library" in the header while searching goes back to the start page.
  function onHash() {
    if (location.hash === '#/library') query = '';
  }

  onMount(() => {
    const key = `library:${q}`;
    const stop = rememberScroll(key);
    void tick().then(() => restoreScroll(key));
    window.addEventListener('hashchange', onHash);
    return () => {
      stop();
      window.removeEventListener('hashchange', onHash);
    };
  });
</script>

<div class="page wide">
  <h1>{title}</h1>
  {#if intro}
    <p class="muted lead">Everything on the stick works offline: search it, or browse by topic and A to Z.</p>
  {/if}

  {#if app.status?.library.available === false}
    <p class="error-box" role="alert">
      The library on the stick could not be opened{app.status.library.error ? `: ${app.status.library.error}` : '.'}
    </p>
  {/if}

  <LibrarySearch bind:query bind:noResults autofocus={!q}>
    <QuickTopics filter={trimmed} />
  </LibrarySearch>
  {#if showBrowse}
    <BrowsePanels />
  {/if}
</div>

<style>
  .wide {
    max-width: 980px;
  }
  .lead {
    margin: -0.25rem 0 0.9rem;
  }
</style>
