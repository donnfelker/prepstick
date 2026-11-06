<script lang="ts">
  // Shown on hosts without enough memory for the chat model: the library itself,
  // with a short note on why chat is off.
  import LibraryPage from './LibraryPage.svelte';
</script>

<div class="note-wrap">
  <p class="notice note">
    <strong>Library only on this computer.</strong> This computer does not have enough memory for the chat model, so chat
    is off. Everything below works: search and read the whole offline library and your own documents. On a computer with 8
    GB of memory or more, Prep Stick can also answer questions in chat.
  </p>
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
