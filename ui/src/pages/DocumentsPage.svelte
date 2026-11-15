<script lang="ts">
  import { api } from '../lib/api';
  import { formatBytes } from '../lib/clipboard';
  import { readerHref } from '../lib/links';
  import type { DocumentInfo } from '../lib/types';
  import Icon from '../components/Icon.svelte';
  import { library } from '../lib/library.svelte';
  import { browseHref } from '../lib/links';

  const MAX_BYTES = 50 * 1024 * 1024;
  const ALLOWED = ['.pdf', '.txt', '.md'];

  let docs = $state<DocumentInfo[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let uploading = $state<string | null>(null);
  let dragging = $state(false);
  let input: HTMLInputElement;

  async function load() {
    try {
      docs = await api.documents();
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loaded = true;
    }
  }
  void load();

  async function addFiles(files: FileList | File[] | null) {
    if (!files) return;
    for (const f of Array.from(files)) {
      const ext = f.name.slice(f.name.lastIndexOf('.')).toLowerCase();
      if (!ALLOWED.includes(ext)) {
        error = `${f.name} is not a PDF, .txt, or .md file.`;
        continue;
      }
      if (f.size > MAX_BYTES) {
        error = `${f.name} is ${formatBytes(f.size)}. The limit is 50 MB.`;
        continue;
      }
      uploading = f.name;
      error = null;
      try {
        await api.uploadDocument(f);
      } catch (e) {
        error = `Could not add ${f.name}: ${e instanceof Error ? e.message : String(e)}`;
      }
    }
    uploading = null;
    if (input) input.value = '';
    library.invalidate();
    await load();
  }

  async function remove(d: DocumentInfo) {
    if (!confirm(`Remove "${d.file_name}" from the stick?`)) return;
    try {
      await api.deleteDocument(d.id);
      library.invalidate();
      await load();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  function ondrop(e: DragEvent) {
    e.preventDefault();
    dragging = false;
    void addFiles(e.dataTransfer?.files ?? null);
  }
</script>

<div class="page">
  <h1>Your documents</h1>
  <p>
    Files you add stay on the stick. Answers can cite them, and they show up in library search and under
    <a href={browseHref({ pack: 'documents' })}>My documents</a> in the library.
  </p>

  <div
    class="drop"
    class:dragging
    role="region"
    aria-label="Add files"
    ondragover={(e) => {
      e.preventDefault();
      dragging = true;
    }}
    ondragleave={() => (dragging = false)}
    {ondrop}
  >
    <Icon name="upload" size={28} />
    <p><strong>Drop files here</strong> or</p>
    <label class="btn primary">
      Choose files
      <input
        bind:this={input}
        class="visually-hidden"
        type="file"
        accept=".pdf,.txt,.md,application/pdf,text/plain,text/markdown"
        multiple
        onchange={(e) => addFiles((e.currentTarget as HTMLInputElement).files)}
      />
    </label>
    <p class="muted small">PDF, .txt, or .md. Up to 50 MB each.</p>
  </div>

  <div aria-live="polite">
    {#if uploading}<p class="muted">Adding {uploading}. Large PDFs can take a minute...</p>{/if}
  </div>
  {#if error}<p class="error-box" role="alert">{error}</p>{/if}

  {#if loaded && docs.length === 0}
    <p class="muted">No documents yet.</p>
  {:else if docs.length > 0}
    <ul class="list">
      {#each docs as d (d.id)}
        <li class="card">
          <Icon name="file" />
          <div class="info">
            <a href={readerHref(d.id, 0)}>{d.file_name}</a>
            <span class="muted small">
              {formatBytes(d.size_bytes)} · {d.passage_count} passages · added {new Date(d.added_at).toLocaleDateString()}
            </span>
          </div>
          <button type="button" class="icon-btn" aria-label="Remove {d.file_name}" onclick={() => remove(d)}>
            <Icon name="trash" />
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .drop {
    border: 1px dashed var(--line-strong);
    border-radius: var(--radius);
    padding: 1.5rem 1rem;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.3rem;
    margin: 1rem 0;
    background: var(--surface);
  }
  .drop.dragging {
    border-color: var(--accent);
    background: var(--raised);
  }
  .drop p {
    margin: 0.2rem 0;
  }
  .drop label:focus-within {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .small {
    font-size: 0.85rem;
  }
  .list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--line-strong);
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.7rem 0.8rem;
    border-width: 0 0 1px;
    border-radius: 0;
    background: transparent;
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
  }
</style>
