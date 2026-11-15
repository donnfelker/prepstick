<script lang="ts">
  import { app, navigate } from '../lib/app.svelte';
  import { api } from '../lib/api';
  import { dropSession } from '../lib/chat.svelte';
  import Icon from './Icon.svelte';
  import { tick } from 'svelte';

  let editingId = $state<string | null>(null);
  let editTitle = $state('');
  let error = $state<string | null>(null);

  const activeId = $derived(app.route.name === 'chat' ? app.route.id : null);
  const chats = $derived([...app.chats].sort((a, b) => b.updated_at.localeCompare(a.updated_at)));

  function newChat() {
    navigate('#/');
    app.sidebarOpen = false;
    // Focus the composer on the home screen.
    void tick().then(() => document.getElementById('composer-input')?.focus());
  }

  async function startRename(id: string, title: string) {
    editingId = id;
    editTitle = title;
    await tick();
    const el = document.getElementById(`rename-${id}`) as HTMLInputElement | null;
    el?.focus();
    el?.select();
  }

  async function saveRename(id: string, oldTitle: string) {
    const title = editTitle.trim();
    editingId = null;
    if (!title || title === oldTitle) return;
    try {
      await api.renameChat(id, title);
      await app.refreshChats();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  async function remove(id: string, title: string) {
    if (!confirm(`Delete "${title}"? This cannot be undone.`)) return;
    try {
      await api.deleteChat(id);
      dropSession(id);
      if (activeId === id) navigate('#/');
      await app.refreshChats();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  function day(iso: string): string {
    const d = new Date(iso);
    if (isNaN(d.getTime())) return '';
    const today = new Date();
    if (d.toDateString() === today.toDateString()) return d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
    return d.toLocaleDateString([], { month: 'short', day: 'numeric' });
  }
</script>

<aside class="sidebar" class:open={app.sidebarOpen} aria-label="Chats">
  <button type="button" class="btn new" onclick={newChat}>
    <Icon name="plus" size={18} /> New chat
  </button>
  {#if error}<p class="error-box small" role="alert">{error}</p>{/if}
  {#if app.chatsLoaded && chats.length === 0}
    <p class="muted empty">No chats yet.</p>
  {:else if chats.length > 0}
    <p class="label log">Chat log</p>
  {/if}
  <ul>
    {#each chats as c (c.id)}
      <li class:active={c.id === activeId}>
        {#if editingId === c.id}
          <form
            class="rename"
            onsubmit={(e) => {
              e.preventDefault();
              saveRename(c.id, c.title);
            }}
          >
            <label class="visually-hidden" for="rename-{c.id}">Chat name</label>
            <input
              id="rename-{c.id}"
              type="text"
              bind:value={editTitle}
              maxlength="120"
              onkeydown={(e) => e.key === 'Escape' && (editingId = null)}
              onblur={() => saveRename(c.id, c.title)}
            />
          </form>
        {:else}
          <a href="#/chat/{encodeURIComponent(c.id)}" aria-current={c.id === activeId ? 'page' : undefined}>
            <span class="title">{c.title}</span>
            <span class="when">{day(c.updated_at)}</span>
          </a>
          <span class="actions">
            <button type="button" class="icon-btn" aria-label="Rename {c.title}" onclick={() => startRename(c.id, c.title)}>
              <Icon name="edit" size={16} />
            </button>
            <button type="button" class="icon-btn" aria-label="Delete {c.title}" onclick={() => remove(c.id, c.title)}>
              <Icon name="trash" size={16} />
            </button>
          </span>
        {/if}
      </li>
    {/each}
  </ul>
</aside>
{#if app.sidebarOpen}
  <button type="button" class="scrim" aria-label="Close chats" onclick={() => (app.sidebarOpen = false)}></button>
{/if}

<style>
  .sidebar {
    width: 290px;
    flex-shrink: 0;
    border-right: 1px solid var(--line);
    background: var(--ground);
    display: flex;
    flex-direction: column;
    padding: 1.1rem 0.9rem;
    overflow-y: auto;
  }
  .new {
    margin: 0 0 1.1rem;
  }
  .log {
    margin: 0 0 0.4rem 0.75rem;
    font-size: 11px;
  }
  .empty {
    padding: 0 0.5rem;
    font-size: 15px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  li {
    display: flex;
    align-items: center;
    border-left: 2px solid transparent;
    position: relative;
  }
  li:hover {
    background: var(--panel);
  }
  li.active {
    background: var(--panel);
    border-left-color: var(--accent);
  }
  li a {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    padding: 0.6rem 0.75rem;
    color: var(--muted);
    text-decoration: none;
  }
  li.active a,
  li:hover a {
    color: var(--text);
  }
  .title {
    font-size: 15px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .when {
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .actions {
    display: flex;
    opacity: 0;
  }
  li:hover .actions,
  li:focus-within .actions,
  li.active .actions {
    opacity: 1;
  }
  .actions .icon-btn {
    width: 34px;
    height: 34px;
  }
  .rename {
    flex: 1;
    padding: 0.2rem;
  }
  .rename input {
    width: 100%;
  }
  .small {
    font-size: 14px;
  }
  .scrim {
    display: none;
  }
  @media (hover: none) {
    .actions {
      opacity: 1;
    }
  }
  @media (max-width: 760px) {
    .sidebar {
      position: fixed;
      top: 0;
      bottom: 0;
      left: 0;
      z-index: 80;
      width: min(300px, 85vw);
      transform: translateX(-105%);
      transition: transform 0.2s ease;
      border-right: 1px solid var(--line-strong);
    }
    .sidebar:not(.open) {
      visibility: hidden;
    }
    .sidebar.open {
      transform: none;
    }
    .scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 70;
      background: rgb(0 0 0 / 0.55);
      border: 0;
    }
  }
</style>
