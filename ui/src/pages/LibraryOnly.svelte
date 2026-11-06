<script lang="ts">
  // Shown when there is no chat model: the library itself, with a short note on why.
  // Either this computer lacks the memory, or this stick ships without a chat model
  // (a model is left off until it passes the safety review, see evals/gate.json).
  import LibraryPage from './LibraryPage.svelte';
  import { app } from '../lib/app.svelte';

  const lowMemory = $derived(app.status?.host_tier === 'library_only');
</script>

<div class="note-wrap">
  {#if lowMemory}
    <p class="notice note">
      <strong>Library only on this computer.</strong> This computer does not have enough memory for the chat model, so chat
      is off. Everything below works: search and read the whole offline library and your own documents. On a computer with 8
      GB of memory or more, Prep Stick can also answer questions in chat.
    </p>
  {:else}
    <p class="notice note">
      <strong>Library only.</strong> This stick has no chat model. Everything below works: browse, search, and read the whole
      offline library and your own documents.
    </p>
  {/if}
</div>
<LibraryPage intro={false} />

<style>
  .note-wrap {
    max-width: 980px;
    margin: 0 auto;
    padding: 1rem 1rem 0;
  }
  .note {
    margin: 0;
  }
</style>
