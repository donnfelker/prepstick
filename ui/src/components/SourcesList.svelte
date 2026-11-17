<script lang="ts">
  import type { Source } from '../lib/types';
  import { readerHref, rewritePrepLink } from '../lib/links';

  let { sources }: { sources: Source[] } = $props();

  function href(s: Source): string {
    return rewritePrepLink(s.local_link) ?? readerHref(s.article_id, s.passage);
  }
</script>

{#if sources.length > 0}
  <section class="sources" aria-label="Sources">
    <h3>Sources</h3>
    <ol>
      {#each sources as s, i (s.article_id + ':' + (s.passage ?? '') + ':' + i)}
        <li>
          <a href={href(s)} class="title">{s.title}</a>
          {#if s.passage !== null && s.passage !== undefined}<span class="muted"> (passage {s.passage + 1})</span>{/if}
          {#if s.historical}
            <span class="historical" title="From a book published before 1931. Its methods may be out of date or unsafe. Check a current source.">
              <span class="sq" aria-hidden="true"></span>Historical book
            </span>
          {/if}
          {#if s.original_url && s.original_url.startsWith('/library/original/')}
            <a class="orig" href={s.original_url} target="_blank" rel="noopener" title="Opens the original PDF at this page in a new tab">View original page</a>
          {/if}
          <div class="meta">
            {#if s.source_url}
              <span class="url">
                Original:
                <a href={s.source_url} target="_blank" rel="noopener noreferrer" title="Opens in your browser only if you are online">{s.source_url}</a>
              </span>
            {/if}
            {#if s.license}<span>License: {s.license}</span>{/if}
            {#if s.credit}<span>{s.credit}</span>{/if}
          </div>
        </li>
      {/each}
    </ol>
  </section>
{/if}

<style>
  .sources {
    margin-top: 1rem;
    border-top: 1px solid var(--line);
    padding-top: 0.75rem;
  }
  h3 {
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.16em;
    color: var(--dim);
    margin: 0 0 0.5rem;
  }
  ol {
    margin: 0;
    padding-left: 2.2em;
  }
  li {
    margin: 0.45rem 0;
    font-size: 15px;
  }
  li::marker {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--accent);
    content: '[' counter(list-item) ']  ';
  }
  .title {
    font-weight: 600;
    color: var(--text);
    text-decoration-color: var(--line-strong);
  }
  .title:hover {
    text-decoration-color: var(--accent);
  }
  .orig {
    margin-left: 0.6rem;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .historical {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    margin-left: 0.6rem;
    padding: 0 0.45rem;
    min-height: 24px;
    border: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--caution);
    white-space: nowrap;
    vertical-align: middle;
  }
  .sq {
    width: 8px;
    height: 8px;
    background: var(--caution);
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.2rem 0.9rem;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .url {
    overflow-wrap: anywhere;
    text-transform: none;
  }
  .url a {
    color: var(--dim);
  }
</style>
