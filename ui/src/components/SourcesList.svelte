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
    margin-top: 0.75rem;
    border-top: 1px solid var(--border);
    padding-top: 0.6rem;
  }
  h3 {
    font-size: 0.85rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    margin: 0 0 0.35rem;
  }
  ol {
    margin: 0;
    padding-left: 1.4em;
  }
  li {
    margin: 0.3rem 0;
  }
  .title {
    font-weight: 600;
  }
  .orig {
    margin-left: 0.5rem;
    font-size: 0.85rem;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.2rem 0.9rem;
    font-size: 0.85rem;
    color: var(--text-muted);
  }
  .url {
    overflow-wrap: anywhere;
  }
  .url a {
    color: var(--text-muted);
  }
</style>
