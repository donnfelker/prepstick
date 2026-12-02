<script lang="ts">
  // #/library/<id>?p=<passage>: the full reader. Table of contents, find in this
  // article, previous and next part, breadcrumb back to the browse list, font size,
  // and a print view. The chat side panel uses the smaller ArticleView instead.
  import { onMount, tick } from 'svelte';
  import { api } from '../lib/api';
  import { DOCUMENTS_LABEL, DOCUMENTS_PACK } from '../lib/browse';
  import { collectHeadings, markMatches, type TocEntry } from '../lib/find';
  import { library, scroller } from '../lib/library.svelte';
  import { browseHref } from '../lib/links';
  import type { Article } from '../lib/types';
  import Breadcrumbs from '../components/Breadcrumbs.svelte';
  import Icon from '../components/Icon.svelte';
  import PassageBody from '../components/PassageBody.svelte';
  import { hasPdfOriginal, originalPageUrl } from '../lib/originals';

  const SIZES = [16, 18, 20, 22, 25, 28, 32];
  const SIZE_KEY = 'prepstick.reader.fontSize';

  let { id, passage }: { id: string; passage: number | null } = $props();

  let article = $state<Article | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let body = $state<HTMLElement>();
  let toc = $state<TocEntry[]>([]);
  let current = $state(0);

  // Find in this article.
  let findOpen = $state(false);
  let findText = $state('');
  let findInput = $state<HTMLInputElement>();
  let marks: HTMLElement[] = [];
  let markCount = $state(0);
  let markIndex = $state(-1);

  let sizeIndex = $state(readSize());

  void library.load();

  const isDoc = $derived(article?.origin === 'documents' || id.startsWith('doc-'));
  const packName = $derived.by(() => {
    if (isDoc) return DOCUMENTS_LABEL;
    const p = article?.pack;
    if (!p) return null;
    return library.index?.packs.find((x) => x.id === p)?.name ?? p;
  });
  const category = $derived(article?.category && article.category !== 'Other' ? article.category : null);
  const count = $derived(article?.passages.length ?? 0);
  const hasOriginal = $derived(hasPdfOriginal(article));
  /** Page of the part in view, when the original is a paged PDF. */
  const currentPage = $derived(article?.passages[current]?.page ?? null);

  const crumbs = $derived.by(() => {
    const items: { label: string; href?: string }[] = [{ label: 'Library', href: '#/library' }];
    if (isDoc) items.push({ label: DOCUMENTS_LABEL, href: browseHref({ pack: DOCUMENTS_PACK }) });
    else if (article?.pack && packName) {
      items.push({ label: packName, href: browseHref({ pack: article.pack }) });
      if (category) items.push({ label: category, href: browseHref({ pack: article.pack, category }) });
    }
    if (article) items.push({ label: article.title });
    return items;
  });

  function readSize(): number {
    try {
      const v = Number(localStorage.getItem(SIZE_KEY));
      const i = SIZES.indexOf(v);
      return i >= 0 ? i : 1;
    } catch {
      return 1;
    }
  }

  function setSize(i: number) {
    sizeIndex = Math.max(0, Math.min(SIZES.length - 1, i));
    try {
      localStorage.setItem(SIZE_KEY, String(SIZES[sizeIndex]));
    } catch {
      // Private window or blocked storage: the size still applies for this visit.
    }
  }

  onMount(() => {
    api
      .article(id)
      .then((a) => (article = a))
      .catch((e) => {
        error = e?.status === 404 ? 'This article is not on the stick.' : String(e?.message ?? e);
      })
      .finally(() => (loading = false));
  });

  // After the article renders: contents, start position, and part tracking.
  $effect(() => {
    if (!article || !body) return;
    const root = body;
    const sc = scroller();
    void tick().then(() => {
      toc = collectHeadings(root);
      if (passage !== null && passage !== undefined) {
        current = passage;
        const el = root.querySelector<HTMLElement>(`[data-passage="${passage}"]`);
        el?.scrollIntoView({ block: 'start' });
        el?.focus({ preventScroll: true });
      } else if (sc) {
        sc.scrollTop = 0;
      }
    });
    if (!sc) return;
    const io = new IntersectionObserver(
      (entries) => {
        const seen = entries.filter((e) => e.isIntersecting).map((e) => Number((e.target as HTMLElement).dataset.passage));
        if (seen.length) current = Math.min(...seen);
      },
      { root: sc, rootMargin: '-20% 0px -70% 0px' },
    );
    root.querySelectorAll('[data-passage]').forEach((el) => io.observe(el));
    return () => io.disconnect();
  });

  function goPart(i: number) {
    if (!body || i < 0 || i >= count) return;
    const el = body.querySelector<HTMLElement>(`[data-passage="${i}"]`);
    if (!el) return;
    current = i;
    el.scrollIntoView({ block: 'start' });
    el.focus({ preventScroll: true });
    history.replaceState(history.state, '', `#/library/${encodeURIComponent(id)}?p=${i}`);
  }

  function goHeading(e: TocEntry) {
    const el = document.getElementById(e.id);
    el?.scrollIntoView({ block: 'start' });
  }

  // ---------- find ----------

  async function openFind() {
    findOpen = true;
    await tick();
    findInput?.focus();
    findInput?.select();
  }

  function closeFind() {
    findOpen = false;
    findText = '';
    runFind('');
  }

  function runFind(term: string) {
    if (!body) return;
    marks = markMatches(body, term);
    markCount = marks.length;
    markIndex = -1;
    if (marks.length) step(1);
  }

  function step(dir: 1 | -1) {
    if (!marks.length) return;
    marks[markIndex]?.classList.remove('current');
    markIndex = (markIndex + dir + marks.length) % marks.length;
    const m = marks[markIndex];
    m.classList.add('current');
    m.scrollIntoView({ block: 'center' });
  }

  let findTimer: ReturnType<typeof setTimeout> | undefined;
  function onFindInput() {
    clearTimeout(findTimer);
    findTimer = setTimeout(() => runFind(findText), 120);
  }

  function onFindKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      clearTimeout(findTimer);
      if (markCount === 0 && findText.trim()) runFind(findText);
      else step(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      closeFind();
    }
  }

  function onKey(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'f' && article) {
      e.preventDefault();
      void openFind();
    }
  }

  function back() {
    if (history.length > 1) history.back();
    else location.hash = crumbs.length > 1 ? (crumbs[crumbs.length - 2].href ?? '#/library') : '#/library';
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="reader" style="--reader-size: {SIZES[sizeIndex]}px">
  <div class="sticky no-print" class:finding={findOpen}>
    <div class="toolbar" role="toolbar" aria-label="Reader tools">
      <button type="button" class="btn small" onclick={back}><Icon name="back" size={16} /> Back</button>
      <span class="grow"></span>
      {#if article}
        {#if count > 1}
          <span class="parts">
            <button type="button" class="btn small" onclick={() => goPart(current - 1)} disabled={current <= 0} aria-label="Previous part">‹ Prev</button>
            <span class="part-n" aria-live="polite">Part {current + 1} of {count}</span>
            <button type="button" class="btn small" onclick={() => goPart(current + 1)} disabled={current >= count - 1} aria-label="Next part">Next ›</button>
          </span>
        {/if}
        <span class="sizes" role="group" aria-label="Text size">
          <button type="button" class="btn small" onclick={() => setSize(sizeIndex - 1)} disabled={sizeIndex === 0} aria-label="Smaller text">A−</button>
          <button type="button" class="btn small big" onclick={() => setSize(sizeIndex + 1)} disabled={sizeIndex === SIZES.length - 1} aria-label="Larger text">A+</button>
        </span>
        <button type="button" class="btn small" onclick={openFind} aria-keyshortcuts="Control+F Meta+F"><Icon name="search" size={16} /> Find</button>
        <button type="button" class="btn small" onclick={() => window.print()}>Print</button>
        {#if hasOriginal}
          <a
            class="btn small"
            href={originalPageUrl(id, current)}
            target="_blank"
            rel="noopener"
            title={currentPage ? `Opens the original PDF at page ${currentPage} in a new tab` : 'Opens the original PDF in a new tab'}
            >View original page</a
          >
        {/if}
      {/if}
  </div>

  {#if findOpen}
    <div class="findbar" role="search">
      <label class="visually-hidden" for="find-q">Find in this article</label>
      <input
        id="find-q"
        bind:this={findInput}
        type="search"
        bind:value={findText}
        oninput={onFindInput}
        onkeydown={onFindKey}
        placeholder="Find in this article"
        autocomplete="off"
        spellcheck="false"
      />
      <span class="find-n" aria-live="polite">
        {#if findText.trim()}{markCount === 0 ? 'No matches' : `${markIndex + 1} of ${markCount}`}{/if}
      </span>
      <button type="button" class="btn small" onclick={() => step(-1)} disabled={markCount === 0} aria-label="Previous match">↑</button>
      <button type="button" class="btn small" onclick={() => step(1)} disabled={markCount === 0} aria-label="Next match">↓</button>
      <button type="button" class="icon-btn" onclick={closeFind} aria-label="Close find"><Icon name="close" size={18} /></button>
    </div>
  {/if}
  </div>

  <div class="layout" class:has-toc={toc.length > 1}>
    {#if toc.length > 1}
      <aside class="toc no-print" aria-label="Contents">
        <details open>
          <summary>Contents</summary>
          <ol>
            {#each toc as t (t.id)}
              <li class="l{t.level}"><button type="button" onclick={() => goHeading(t)}>{t.text}</button></li>
            {/each}
          </ol>
        </details>
      </aside>
    {/if}

    <article class="main">
      {#if loading}
        <p class="muted" role="status">Opening the article...</p>
      {:else if error}
        <p class="error-box" role="alert">{error} <a href="#/library">Go to the library</a></p>
      {:else if article}
        <Breadcrumbs items={crumbs} />
        <header>
          <h1>{article.title}</h1>
          <dl class="meta">
            {#if packName}<div><dt>From</dt><dd>{packName}{category ? ` › ${category}` : ''}</dd></div>{/if}
            {#if article.source_url}
              <div>
                <dt>Original source</dt>
                <dd class="url">
                  <a href={article.source_url} target="_blank" rel="noopener noreferrer" title="Opens only if this computer is online">{article.source_url}</a>
                </dd>
              </div>
            {/if}
            {#if article.license}<div><dt>License</dt><dd>{article.license}</dd></div>{/if}
            {#if article.credit}<div><dt>Credit</dt><dd>{article.credit}</dd></div>{/if}
            {#if hasOriginal}
              <div>
                <dt>Original file</dt>
                <dd><a href={originalPageUrl(id)} target="_blank" rel="noopener">PDF on this stick</a> (opens in a new tab)</dd>
              </div>
            {/if}
          </dl>
        </header>
        <div class="body" bind:this={body}>
          {#each article.passages as p (p.index)}
            <section
              class="passage"
              class:hl={p.index === passage}
              data-passage={p.index}
              id="passage-{p.index}"
              tabindex="-1"
              aria-label={count > 1 ? `Part ${p.index + 1} of ${count}` : undefined}
            >
              {#if hasOriginal && p.page && p.page !== article.passages[p.index - 1]?.page}
                <a class="page-link no-print" href={originalPageUrl(id, p.index)} target="_blank" rel="noopener" title="Open this page of the original PDF">Page {p.page}</a>
              {/if}
              <PassageBody text={p.text} images={p.images} pack={article.pack} />
            </section>
          {/each}
        </div>
        {#if count > 1}
          <nav class="end no-print" aria-label="Parts">
            <button type="button" class="btn" onclick={() => goPart(0)}>Back to the top</button>
          </nav>
        {/if}
        <p class="print-only foot">
          From Prep Stick{packName ? `, ${packName}` : ''}.{article.source_url ? ` Original source: ${article.source_url}.` : ''}{article.license
            ? ` License: ${article.license}.`
            : ''}{article.credit ? ` ${article.credit}` : ''}
        </p>
      {/if}
    </article>
  </div>
</div>

<style>
  .reader {
    max-width: 1200px;
    margin: 0 auto;
    padding: 0 1rem 3rem;
  }
  .sticky {
    position: sticky;
    top: 0;
    z-index: 20;
    background: var(--bg);
    padding-bottom: 0.25rem;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    padding: 0.5rem 0;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }
  .grow {
    flex: 1;
  }
  .parts,
  .sizes {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
  }
  .part-n {
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.1em;
    white-space: nowrap;
    padding: 0 0.25rem;
  }
  .big {
    font-size: 1.05rem;
  }
  .findbar {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.5rem;
    margin-top: 0.5rem;
    background: var(--panel);
    border: 1px solid var(--line);
    border-top: 2px solid var(--accent);
    border-radius: var(--radius);
  }
  .findbar input {
    flex: 1;
    min-width: 0;
  }
  .find-n {
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.1em;
    min-width: 5.5em;
    color: var(--text-muted);
  }
  .layout {
    display: block;
    margin-top: 1rem;
  }
  .main {
    max-width: 800px;
    margin: 0 auto;
    min-width: 0;
  }
  .toc details {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    padding: 0.5rem 0.75rem;
    margin-bottom: 1rem;
  }
  .toc summary {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
    cursor: pointer;
    min-height: 32px;
    display: flex;
    align-items: center;
  }
  .toc ol {
    list-style: none;
    margin: 0.4rem 0 0;
    padding: 0;
  }
  .toc button {
    border: 0;
    background: none;
    color: var(--text);
    text-align: left;
    padding: 0.3rem 0.4rem;
    width: 100%;
    border-radius: var(--radius);
    line-height: 1.3;
  }
  .toc button:hover {
    background: var(--raised);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .toc .l3 {
    padding-left: 0.9rem;
  }
  .toc .l4 {
    padding-left: 1.8rem;
  }
  @media (min-width: 1100px) {
    .layout.has-toc {
      display: grid;
      grid-template-columns: 250px minmax(0, 800px);
      gap: 2rem;
      justify-content: center;
    }
    .toc details {
      position: sticky;
      top: 4rem;
      max-height: calc(100vh - 9rem);
      overflow-y: auto;
    }
    .main {
      margin: 0;
    }
  }
  header {
    margin-bottom: 1rem;
  }
  h1 {
    font-size: calc(var(--reader-size) * 1.6);
    line-height: 1.2;
    margin: 0 0 0.5rem;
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
  .body {
    font-size: var(--reader-size);
    line-height: 1.6;
  }
  .passage {
    padding: 0.5rem 0.75rem;
    margin: 0 -0.75rem 0.25rem;
    border-radius: var(--radius);
    border-left: 2px solid transparent;
    scroll-margin-top: 4.5rem;
  }
  .passage.hl {
    background: var(--panel);
    border-left-color: var(--accent);
  }
  .page-link {
    float: right;
    margin: 0 0 0.25rem 0.75rem;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .passage:focus {
    outline: none;
  }
  .passage:focus-visible {
    outline: 0;
  }
  .body :global(h1),
  .body :global(h2),
  .body :global(h3),
  .body :global(h4) {
    scroll-margin-top: 4.5rem;
  }
  .body :global(mark.find-hit) {
    background: var(--highlight);
    color: inherit;
    outline: 1px solid var(--caution);
    border-radius: 0;
  }
  .body :global(mark.find-hit.current) {
    background: var(--accent);
    color: var(--accent-text);
  }
  .end {
    display: flex;
    justify-content: center;
    margin-top: 1.5rem;
  }
  .print-only {
    display: none;
  }
  @media (max-width: 600px) {
    .reader {
      padding: 0 0.75rem 3rem;
    }
    /* Two rows of tools take too much of a phone screen; pin them only while finding. */
    .sticky:not(.finding) {
      position: static;
    }
    .toolbar .btn.small {
      padding: 0.2em 0.55em;
    }
  }

  @media print {
    :global(header.bar),
    :global(.no-print),
    :global(.skip),
    :global(.banner) {
      display: none !important;
    }
    :global(html),
    :global(body),
    :global(#app),
    :global(.shell),
    :global(.content),
    :global(main) {
      height: auto !important;
      overflow: visible !important;
      display: block !important;
      background: #fff !important;
      color: #000 !important;
    }
    .reader {
      max-width: none;
      padding: 0;
    }
    .layout,
    .layout.has-toc {
      display: block;
      margin: 0;
    }
    .main {
      max-width: none;
    }
    .body {
      font-size: 12pt;
    }
    h1 {
      font-size: 18pt;
    }
    .passage,
    .passage.hl {
      background: none;
      border: 0;
      margin: 0;
      padding: 0;
    }
    .body :global(mark.find-hit) {
      background: none;
      outline: 0;
    }
    .print-only {
      display: block;
      margin-top: 1.5rem;
      font-size: 10pt;
      border-top: 1px solid #999;
      padding-top: 0.5rem;
    }
    .meta,
    .meta a {
      color: #000;
    }
  }
</style>
