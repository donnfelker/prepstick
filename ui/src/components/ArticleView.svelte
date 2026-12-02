<script lang="ts">
  import { api } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import type { Article } from '../lib/types';
  import { hasPdfOriginal, originalPageUrl } from '../lib/originals';
  import PassageBody from './PassageBody.svelte';
  import { tick } from 'svelte';

  let { articleId, passage = null, inPanel = false }: { articleId: string; passage?: number | null; inPanel?: boolean } =
    $props();

  let article = $state<Article | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let container: HTMLElement;

  const packName = $derived.by(() => {
    const id = article?.pack;
    if (!id) return article?.id.startsWith('doc-') ? 'Your documents' : null;
    return app.status?.library.packs.find((p) => p.id === id)?.name ?? id;
  });

  $effect(() => {
    const id = articleId;
    loading = true;
    error = null;
    api
      .article(id)
      .then((a) => {
        if (id === articleId) article = a;
      })
      .catch((e) => {
        article = null;
        error = e?.code === 'not_found' || e?.status === 404 ? 'This article is not on the stick.' : String(e?.message ?? e);
      })
      .finally(() => (loading = false));
  });

  // Scroll the highlighted passage into view whenever the article or passage changes.
  $effect(() => {
    const p = passage;
    if (!article || p === null || p === undefined) return;
    void tick().then(() => {
      const el = container?.querySelector<HTMLElement>(`[data-passage="${p}"]`);
      if (!el) return;
      const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      el.scrollIntoView({ block: 'start', behavior: reduce ? 'auto' : 'smooth' });
      if (!inPanel) el.focus({ preventScroll: true });
    });
  });
</script>

<div class="article" class:in-panel={inPanel} bind:this={container}>
  {#if loading && !article}
    <p class="muted" role="status">Opening the article...</p>
  {:else if error}
    <p class="error-box" role="alert">{error}</p>
  {:else if article}
    <header>
      <h1 class:small={inPanel}>{article.title}</h1>
      <dl class="meta">
        {#if packName}<div><dt>From</dt><dd>{packName}</dd></div>{/if}
        {#if article.source_url}
          <div>
            <dt>Original source</dt>
            <dd class="url">
              <a href={article.source_url} target="_blank" rel="noopener noreferrer" title="Opens in your browser only if you are online">{article.source_url}</a>
            </dd>
          </div>
        {/if}
        {#if article.license}<div><dt>License</dt><dd>{article.license}</dd></div>{/if}
        {#if article.credit}<div><dt>Credit</dt><dd>{article.credit}</dd></div>{/if}
        {#if hasPdfOriginal(article)}
          <div>
            <dt>Original</dt>
            <dd>
              <a href={originalPageUrl(article.id, passage)} target="_blank" rel="noopener" title="Opens the original PDF in a new tab">View original page</a>
            </dd>
          </div>
        {/if}
      </dl>
    </header>
    {#each article.passages as p (p.index)}
      <section
        class="passage"
        class:hl={p.index === passage}
        data-passage={p.index}
        id="passage-{p.index}"
        tabindex="-1"
        aria-label={p.index === passage ? `Cited passage ${p.index + 1}` : undefined}
      >
        <PassageBody text={p.text} images={p.images} pack={article.pack} />
      </section>
    {/each}
  {/if}
</div>

<style>
  header {
    margin-bottom: 1rem;
  }
  h1 {
    font-size: 1.6rem;
    line-height: 1.25;
    margin: 0 0 0.5rem;
  }
  h1.small {
    font-size: 1.2rem;
  }
  .meta {
    margin: 0;
    font-size: 0.92rem;
    color: var(--muted);
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }
  .meta div {
    display: flex;
    gap: 0.5em;
  }
  .meta dt {
    font-family: var(--mono);
    font-size: 11.5px;
    font-weight: 500;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--dim);
    flex-shrink: 0;
    padding-top: 0.15em;
  }
  .meta dd {
    margin: 0;
  }
  .url {
    overflow-wrap: anywhere;
  }
  .passage {
    padding: 0.5rem 0.75rem;
    margin: 0 -0.75rem 0.25rem;
    border-radius: var(--radius);
    border-left: 2px solid transparent;
    scroll-margin-top: 1rem;
  }
  .passage.hl {
    background: var(--panel);
    border-left-color: var(--accent);
  }
  .passage:focus {
    outline: none;
  }
  .passage:focus-visible {
    outline: 2px solid var(--focus);
  }
</style>
