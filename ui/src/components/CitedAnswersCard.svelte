<script lang="ts">
  // First-run card in the chat: answers list their sources and a tap opens the page.
  // Shown once; dismissing it saves `citations_card_seen` (see lib/citedAnswers.ts).
  // Field Kit: hairline panel with bracket corners (a panel to read), mono label,
  // sentence-case text, citation markers in mono orange, a secondary button.
  import { app } from '../lib/app.svelte';
  import { CARD_DISMISS, CARD_LABEL, CARD_LINES, dismissCard, shouldShowCard } from '../lib/citedAnswers';

  // Read from app.settings, not local state: ChatView (and this card) is rebuilt for
  // every chat, and a dismissal on a phone must hold until the page reloads.
  const show = $derived(shouldShowCard(app.settings));

  function dismiss() {
    void dismissCard(
      app.isPhone,
      (patch) => app.saveSettings(patch),
      () => {
        if (app.settings) app.settings = { ...app.settings, citations_card_seen: true };
      },
    );
  }
</script>

{#if show}
  <section class="card" aria-label="How sources work">
    <p class="label">{CARD_LABEL}</p>
    <ul>
      {#each CARD_LINES as line (line)}
        <li>
          {#each line.split('[1]') as part, i (i)}{#if i > 0}<span class="cite">[1]</span>{/if}{part}{/each}
        </li>
      {/each}
    </ul>
    <button type="button" class="btn" onclick={dismiss}>{CARD_DISMISS}</button>
  </section>
{/if}

<style>
  .card {
    position: relative;
    border: 1px solid var(--line);
    background: var(--panel);
    padding: 1rem 1.1rem 1.1rem;
    margin: 0 0 1.25rem;
  }
  .card::before,
  .card::after {
    content: '';
    position: absolute;
    width: 16px;
    height: 16px;
    pointer-events: none;
  }
  .card::before {
    top: -1px;
    left: -1px;
    border-top: 2px solid var(--text);
    border-left: 2px solid var(--text);
  }
  .card::after {
    bottom: -1px;
    right: -1px;
    border-bottom: 2px solid var(--text);
    border-right: 2px solid var(--text);
  }
  .label {
    margin: 0 0 0.6rem;
  }
  ul {
    margin: 0 0 0.9rem;
    padding-left: 1.2em;
  }
  li {
    margin: 0.3rem 0;
    font-size: 17px;
    line-height: 1.55;
  }
  .cite {
    font-family: var(--mono);
    font-size: 0.85em;
    color: var(--accent);
  }
</style>
