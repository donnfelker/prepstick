<script lang="ts">
  // One quiet line on the chat home screen when the stick is more than 6 months old.
  // Field Kit: hairline rule, mono label, sentence-case text, ghost button. No status
  // color (it is information, not a warning).
  import {
    hiddenUntilAfterDismiss,
    readHiddenUntil,
    shouldShow,
    staleText,
    writeHiddenUntil,
  } from '../lib/staleStick';

  let { built }: { built: string | null | undefined } = $props();

  let hiddenUntil = $state(readHiddenUntil());
  const show = $derived(!!built && shouldShow(built, new Date(), hiddenUntil));

  function dismiss() {
    const until = hiddenUntilAfterDismiss(new Date());
    writeHiddenUntil(until);
    hiddenUntil = until;
  }
</script>

{#if show && built}
  <div class="stale" role="note">
    <span class="label">Stick // {built}</span>
    <span class="text">{staleText(built)}</span>
    <button type="button" class="dismiss" onclick={dismiss}>Dismiss</button>
  </div>
{/if}

<style>
  .stale {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 1rem;
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    padding: 0.15rem 0;
    margin: 1.4rem 0 0;
    color: var(--muted);
    font-size: 15px;
  }
  .label {
    flex: none;
  }
  .text {
    flex: 1 1 18rem;
    min-width: 0;
    padding: 0.5rem 0;
  }
  .dismiss {
    flex: none;
    min-height: 44px;
    padding: 0 0.6rem;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    font-family: var(--display);
    font-weight: 600;
    font-size: 17px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .dismiss:hover {
    color: var(--text);
  }
</style>
