<script lang="ts" module>
  import type { LetterCounts } from '../lib/types';
  /** Letter counts by "pack|category"; they do not change while the app runs (documents aside). */
  const lettersCache = new Map<string, LetterCounts>();
</script>

<script lang="ts">
  // #/library/browse?pack=..&category=..&letter=..&title=..
  // A pack's categories, or an A to Z list of articles (paged, loads more on scroll).
  import { onMount, tick } from 'svelte';
  import { api, isAbort } from '../lib/api';
  import { DOCUMENTS_LABEL, DOCUMENTS_PACK, countLabel } from '../lib/browse';
  import { cacheList, library, listCache, rememberScroll, restoreScroll, scroller, type ListState } from '../lib/library.svelte';
  import { browseHref, readerHref, type BrowseLocation } from '../lib/links';
  import Breadcrumbs from '../components/Breadcrumbs.svelte';
  import CategoryTiles from '../components/CategoryTiles.svelte';
  import LetterBar from '../components/LetterBar.svelte';
  import BrowsePanels from '../components/BrowsePanels.svelte';

  const PAGE = 200;

  let { loc }: { loc: BrowseLocation } = $props();

  void library.load();

  const isDocs = $derived(loc.pack === DOCUMENTS_PACK);
  // `#/library/browse` with nothing chosen: show every pack, as the Library page does.
  const choosePack = $derived(!loc.pack && !loc.category && !loc.all && !loc.letter && !loc.title);
  const pack = $derived(library.index?.packs.find((p) => p.id === loc.pack) ?? null);
  const packLabel = $derived(isDocs ? DOCUMENTS_LABEL : (pack?.name ?? loc.pack));
  const hasCategories = $derived(
    !!pack && pack.categories.some((c) => c.name !== 'Other'),
  );
  // Category tiles for a pack; a list for everything else.
  const showTiles = $derived(!isDocs && !loc.category && !loc.all && !loc.letter && !loc.title && hasCategories);
  const indexReady = $derived(library.index !== null || library.error !== null);

  // Title filter is local while typing; the address follows with replaceState.
  // svelte-ignore state_referenced_locally
  let title = $state(loc.title);
  // A title prefix already fixes the letter.
  const filter = $derived({
    pack: loc.pack,
    category: loc.category,
    letter: title.trim() ? '' : loc.letter,
    title: title.trim(),
  });
  const key = $derived(browseHref({ ...loc, title: filter.title }));

  let data = $state<ListState | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let controller: AbortController | null = null;
  let sentinel = $state<HTMLElement>();
  let filterTimer: ReturnType<typeof setTimeout> | undefined;

  const letterHref = (l: string) =>
    browseHref({ pack: loc.pack, category: loc.category, all: loc.all, letter: l, title: '' });

  const crumbs = $derived.by(() => {
    const items: { label: string; href?: string }[] = [{ label: 'Library', href: '#/library' }];
    if (choosePack) return items;
    items.push({ label: packLabel, href: browseHref({ pack: loc.pack }) });
    if (loc.category) items.push({ label: loc.category, href: browseHref({ pack: loc.pack, category: loc.category }) });
    else if (loc.all) items.push({ label: 'All A to Z', href: browseHref({ pack: loc.pack, all: true }) });
    if (loc.letter) items.push({ label: loc.letter === '#' ? 'Numbers and symbols' : loc.letter });
    return items;
  });

  const heading = $derived(
    choosePack
      ? 'Browse the library'
      : loc.category
        ? loc.category
        : isDocs
          ? DOCUMENTS_LABEL
          : loc.all
            ? `All ${packLabel || 'library'} A to Z`
            : packLabel,
  );

  async function loadFirst(k: string, f: typeof filter) {
    controller?.abort();
    const c = new AbortController();
    controller = c;
    loading = true;
    error = null;
    const scope = `${f.pack}|${f.category}`;
    try {
      const known = isDocs ? undefined : lettersCache.get(scope);
      const [page, letters] = await Promise.all([
        api.browseArticles(f, 0, PAGE, c.signal),
        known ? Promise.resolve(known) : api.browseLetters({ pack: f.pack, category: f.category }, c.signal),
      ]);
      if (controller !== c) return;
      lettersCache.set(scope, letters);
      data = { articles: page.articles, total: page.total, letters };
      cacheList(k, $state.snapshot(data) as ListState);
    } catch (e) {
      if (!isAbort(e)) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (controller === c) loading = false;
    }
  }

  async function loadMore() {
    if (!data || loading || data.articles.length >= data.total) return;
    const c = new AbortController();
    controller = c;
    loading = true;
    try {
      const page = await api.browseArticles(filter, data.articles.length, PAGE, c.signal);
      if (controller !== c || !data) return;
      data.articles.push(...page.articles);
      data.total = page.total;
      cacheList(key, $state.snapshot(data) as ListState);
    } catch (e) {
      if (!isAbort(e)) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (controller === c) loading = false;
    }
  }

  // Load the list (from the cache when coming Back) whenever the filter changes.
  $effect(() => {
    if (showTiles || choosePack || !indexReady) return;
    const k = key;
    const f = filter;
    const cached = listCache.get(k);
    if (cached) {
      data = cached;
      return;
    }
    void loadFirst(k, f);
  });

  // Remember and restore the scroll position for this exact list.
  onMount(() => {
    const k = key;
    const stop = rememberScroll(k);
    void tick().then(() => restoreScroll(k));
    return stop;
  });

  // Load more when the end of the list comes near.
  $effect(() => {
    const el = sentinel;
    const root = scroller();
    if (!el || !root) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && void loadMore(), {
      root,
      rootMargin: '900px 0px',
    });
    io.observe(el);
    return () => io.disconnect();
  });

  function onTitleInput() {
    clearTimeout(filterTimer);
    filterTimer = setTimeout(() => {
      const href = browseHref({ ...loc, letter: '', title: title.trim() });
      history.replaceState(history.state, '', href);
    }, 250);
  }
</script>

<div class="page wide">
  <Breadcrumbs items={crumbs} />
  <h1>{heading}</h1>

  {#if choosePack}
    <BrowsePanels />
  {:else if !indexReady}
    <p class="muted" role="status">Loading the library index...</p>
  {:else if !isDocs && library.index && !pack && loc.pack}
    <p class="error-box" role="alert">This pack is not on the stick. <a href="#/library">Go to the library</a></p>
  {:else if showTiles && pack}
    <p class="muted">{countLabel(pack.article_count)} · built {pack.date}. Pick a topic, or see every title A to Z.</p>
    <CategoryTiles {pack} />
  {:else}
    <div class="tools">
      <label class="filter">
        <span class="visually-hidden">Find a title starting with</span>
        <input
          type="search"
          bind:value={title}
          oninput={onTitleInput}
          placeholder={isDocs ? 'Find a file by name' : 'Find a title, for example: Bur'}
          autocomplete="off"
          spellcheck="false"
        />
      </label>
      <span class="muted total" aria-live="polite">
        {#if data}{countLabel(data.total, isDocs ? 'file' : 'article')}{#if filter.title}&nbsp;starting with "{filter.title}"{/if}{/if}
      </span>
    </div>
    {#if !filter.title}
      <LetterBar counts={data?.letters ?? null} current={loc.letter} href={letterHref} />
    {/if}

    {#if error}<p class="error-box" role="alert">{error}</p>{/if}

    {#if data}
      {#if data.articles.length === 0 && !loading}
        <p class="muted">
          {#if isDocs && !filter.title && !loc.letter}
            You have not added any files yet. <a href="#/documents">Add files</a>
          {:else}
            Nothing here. Try another letter or <a href={letterHref('')}>show all</a>.
          {/if}
        </p>
      {:else}
        <ol class="list">
          {#each data.articles as a (a.id)}
            <li>
              <a href={readerHref(a.id)}>{a.title}</a>
              {#if !loc.category && a.category && a.category !== 'Other'}<span class="cat">{a.category}</span>{/if}
            </li>
          {/each}
        </ol>
      {/if}
      {#if data.articles.length < data.total}
        <div class="more" bind:this={sentinel}>
          <button type="button" class="btn" onclick={loadMore} disabled={loading}>
            {loading ? 'Loading...' : `Load more (${(data.total - data.articles.length).toLocaleString()} left)`}
          </button>
        </div>
      {/if}
    {:else if loading}
      <p class="muted" role="status">Loading...</p>
    {/if}
  {/if}
</div>

<style>
  .wide {
    max-width: 980px;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
  }
  .filter {
    flex: 1 1 260px;
    max-width: 420px;
  }
  .filter input {
    width: 100%;
    min-height: 46px;
    font-size: 1.05rem;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--line-strong);
  }
  .list li {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.2rem 0.75rem;
    padding: 0.55rem 0.25rem;
    border-bottom: 1px solid var(--border);
    content-visibility: auto;
    contain-intrinsic-size: auto 46px;
  }
  .list a {
    font-size: 1.08rem;
    font-weight: 500;
    color: var(--text);
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .list a:hover {
    color: var(--link);
    text-decoration: underline;
  }
  .cat {
    font-family: var(--mono);
    font-size: 11.5px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .more {
    display: flex;
    justify-content: center;
    padding: 1rem 0;
  }
</style>
