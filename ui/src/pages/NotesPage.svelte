<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { navigate } from '../lib/app.svelte';
  import type { Note, NoteInfo } from '../lib/types';
  import Icon from '../components/Icon.svelte';

  let { id }: { id: string | null } = $props();

  /** Wait this long after the last key press before saving, to keep writes to the stick small. */
  const SAVE_DELAY_MS = 1200;
  const SEARCH_DELAY_MS = 250;

  let notes = $state<NoteInfo[]>([]);
  let loaded = $state(false);
  let query = $state('');
  let error = $state<string | null>(null);
  let note = $state<Note | null>(null);
  let opening = $state(false);
  let title = $state('');
  let body = $state('');
  let saveState = $state<'idle' | 'pending' | 'saving' | 'saved' | 'error'>('idle');
  let titleInput = $state<HTMLInputElement>();

  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let listAbort: AbortController | undefined;

  function message(e: unknown): string {
    return e instanceof Error ? e.message : String(e);
  }

  async function loadList() {
    listAbort?.abort();
    const ctl = new AbortController();
    listAbort = ctl;
    try {
      notes = await api.notes(query, ctl.signal);
      loaded = true;
    } catch (e) {
      if (ctl.signal.aborted) return;
      error = message(e);
      loaded = true;
    }
  }

  // Search titles as the user types.
  $effect(() => {
    void query;
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void loadList(), untrack(() => loaded) ? SEARCH_DELAY_MS : 0);
  });

  // Open the note in the route.
  $effect(() => {
    const want = id;
    untrack(() => void open(want));
  });

  async function open(want: string | null) {
    await flush();
    if (!want) {
      note = null;
      return;
    }
    if (note?.id === want) return;
    opening = true;
    try {
      const n = await api.note(want);
      if (id !== want) return;
      note = n;
      title = n.title;
      body = n.body;
      saveState = 'idle';
      error = null;
    } catch (e) {
      note = null;
      error = message(e);
    } finally {
      opening = false;
    }
  }

  function edited() {
    saveState = 'pending';
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void flush(), SAVE_DELAY_MS);
  }

  /** Save now if there are unsaved changes. */
  async function flush() {
    clearTimeout(saveTimer);
    if (!note || saveState !== 'pending') return;
    const target = note.id;
    const patch = { title, body };
    saveState = 'saving';
    try {
      const saved = await api.updateNote(target, patch);
      notes = [{ id: saved.id, title: saved.title, created_at: saved.created_at, updated_at: saved.updated_at }].concat(
        notes.filter((n) => n.id !== saved.id),
      );
      if (note?.id === target && saveState === 'saving') saveState = 'saved';
    } catch (e) {
      if (note?.id === target) saveState = 'error';
      error = `Could not save the note: ${message(e)}`;
    }
  }

  async function newNote() {
    await flush();
    error = null;
    try {
      const n = await api.createNote();
      notes = [n, ...notes];
      note = n;
      title = n.title;
      body = n.body;
      saveState = 'idle';
      navigate(`#/notes/${encodeURIComponent(n.id)}`);
      await tick();
      titleInput?.select();
    } catch (e) {
      error = message(e);
    }
  }

  async function remove() {
    if (!note) return;
    const target = note;
    if (!confirm(`Delete "${target.title}"? This cannot be undone.`)) return;
    clearTimeout(saveTimer);
    saveState = 'idle';
    try {
      await api.deleteNote(target.id);
      notes = notes.filter((n) => n.id !== target.id);
      note = null;
      navigate('#/notes');
    } catch (e) {
      error = message(e);
    }
  }

  onDestroy(() => {
    clearTimeout(searchTimer);
    listAbort?.abort();
    void flush();
  });

  function when(iso: string): string {
    const d = new Date(iso);
    return d.toDateString() === new Date().toDateString()
      ? d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
      : d.toLocaleDateString();
  }

  const status = $derived(
    saveState === 'pending' || saveState === 'saving'
      ? 'Saving...'
      : saveState === 'saved'
        ? 'Saved on the stick'
        : saveState === 'error'
          ? 'Not saved'
          : '',
  );
</script>

<div class="notes" class:has-note={id !== null}>
  <aside class="list-pane" aria-label="Notes">
    <div class="list-head">
      <h1>Notes</h1>
      <button type="button" class="btn primary small" onclick={newNote}>
        <Icon name="plus" size={16} /> New note
      </button>
    </div>
    <label class="visually-hidden" for="note-search">Search note titles</label>
    <input id="note-search" class="search" type="search" placeholder="Search titles" bind:value={query} />
    {#if loaded && notes.length === 0}
      <p class="muted empty">{query.trim() ? 'No note titles match.' : 'No notes yet. Notes stay on the stick.'}</p>
    {:else}
      <ul>
        {#each notes as n (n.id)}
          <li>
            <a href="#/notes/{encodeURIComponent(n.id)}" aria-current={n.id === id ? 'page' : undefined}>
              <span class="t">{n.title}</span>
              <span class="muted small">{when(n.updated_at)}</span>
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </aside>

  <section class="editor-pane" aria-label="Note">
    {#if error}<p class="error-box" role="alert">{error}</p>{/if}
    {#if note}
      <div class="editor-head">
        <a class="back btn small" href="#/notes"><Icon name="back" size={16} /> All notes</a>
        <span class="muted small" aria-live="polite">{status}</span>
        <button type="button" class="icon-btn" aria-label="Delete this note" onclick={remove}>
          <Icon name="trash" />
        </button>
      </div>
      <label class="visually-hidden" for="note-title">Title</label>
      <input
        id="note-title"
        class="title"
        maxlength="200"
        bind:this={titleInput}
        bind:value={title}
        oninput={edited}
        onblur={() => void flush()}
      />
      <label class="visually-hidden" for="note-body">Note</label>
      <textarea
        id="note-body"
        bind:value={body}
        oninput={edited}
        onblur={() => void flush()}
        placeholder="Write here. Prep Stick saves as you type."
      ></textarea>
    {:else if opening}
      <p class="muted">Opening the note...</p>
    {:else if id === null}
      <div class="placeholder">
        <p>Pick a note on the left, or start a new one.</p>
        <p class="muted small">
          Notes are plain text saved on the stick. Set a passphrase in Settings to lock them with your chats.
        </p>
      </div>
    {/if}
  </section>
</div>

<style>
  .notes {
    display: grid;
    grid-template-columns: minmax(220px, 300px) 1fr;
    height: 100%;
    min-height: 0;
  }
  .list-pane {
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 1rem 0.75rem;
    gap: 0.5rem;
    background: var(--ground);
  }
  .list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .list-head h1 {
    margin: 0;
    font-size: 1.8rem;
  }
  .search {
    width: 100%;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    flex: 1;
  }
  li a {
    display: flex;
    flex-direction: column;
    padding: 0.5rem 0.6rem;
    border-radius: var(--radius);
    color: var(--text);
    text-decoration: none;
  }
  li a:hover {
    background: var(--panel);
  }
  li a[aria-current='page'] {
    background: var(--panel);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .t {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 0.88rem;
  }
  li .small {
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .empty {
    padding: 0 0.4rem;
  }
  .editor-pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 1rem 1.25rem;
    gap: 0.6rem;
  }
  .editor-head {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .editor-head .muted {
    margin-left: auto;
    font-family: var(--mono);
    font-size: 11.5px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .back {
    display: none;
  }
  .title {
    font-size: 1.3rem;
    font-weight: 700;
    width: 100%;
  }
  textarea {
    flex: 1;
    min-height: 12rem;
    width: 100%;
    resize: none;
    font: inherit;
    font-size: 17px;
    line-height: 1.6;
  }
  .placeholder {
    margin: auto;
    max-width: 30rem;
    text-align: center;
  }
  @media (max-width: 760px) {
    .notes {
      grid-template-columns: 1fr;
    }
    .list-pane {
      border-right: 0;
    }
    .notes.has-note .list-pane,
    .notes:not(.has-note) .editor-pane {
      display: none;
    }
    .back {
      display: inline-flex;
    }
  }
</style>
