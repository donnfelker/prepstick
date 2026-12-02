<script lang="ts">
  // A to Z bar. Letters with no articles are disabled. "All" clears the letter.
  import { LETTERS } from '../lib/browse';
  import type { LetterCounts } from '../lib/types';

  let {
    counts,
    current,
    href,
  }: { counts: LetterCounts | null; current: string; href: (letter: string) => string } = $props();
</script>

<nav class="letters" aria-label="Jump to a letter">
  <a class="all" href={href('')} aria-current={current === '' ? 'page' : undefined}>All</a>
  {#each LETTERS as l (l)}
    {@const n = counts?.[l] ?? 0}
    {#if counts && n === 0}
      <span class="off" aria-disabled="true" title="No titles start with {l === '#' ? 'a number or symbol' : l}">{l}</span>
    {:else}
      <a
        href={href(l)}
        aria-current={current === l ? 'page' : undefined}
        aria-label={l === '#' ? `Numbers and symbols, ${n} titles` : `${l}, ${n} titles`}>{l}</a
      >
    {/if}
  {/each}
</nav>

<style>
  .letters {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    margin: 0.5rem 0 0.75rem;
  }
  a,
  span {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 2.4rem;
    min-height: 2.4rem;
    padding: 0 0.3rem;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    background: var(--panel);
    color: var(--text);
    text-decoration: none;
    font-family: var(--mono);
    font-size: 14px;
    font-weight: 500;
    letter-spacing: 0.06em;
  }
  a:hover {
    background: var(--raised);
    border-color: var(--line-strong);
  }
  a[aria-current='page'] {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-text);
  }
  .all {
    padding: 0 0.7rem;
  }
  .off {
    opacity: 0.35;
    border-style: dashed;
    cursor: default;
  }
  @media (max-width: 480px) {
    a,
    span {
      min-width: 2.2rem;
      min-height: 2.4rem;
    }
  }
</style>
