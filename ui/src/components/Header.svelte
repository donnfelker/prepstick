<script lang="ts">
  import { app } from '../lib/app.svelte';
  import Icon from './Icon.svelte';
  import OfflineBadge from './OfflineBadge.svelte';
  import ModelSwitcher from './ModelSwitcher.svelte';

  let menuOpen = $state(false);
  let confirmQuit = $state(false);
  let menuRoot: HTMLElement;
  let dialog = $state<HTMLDialogElement>();

  const r = $derived(app.route.name);
  const onChat = $derived(r === 'home' || r === 'chat');

  function onWindowClick(e: MouseEvent) {
    if (menuOpen && menuRoot && !menuRoot.contains(e.target as Node)) menuOpen = false;
  }

  function askQuit() {
    menuOpen = false;
    confirmQuit = true;
    dialog?.showModal();
  }

  async function doQuit() {
    dialog?.close();
    await app.quit();
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={(e) => e.key === 'Escape' && (menuOpen = false)} />

<header class="bar">
  {#if onChat && app.chatAvailable}
    <button
      type="button"
      class="icon-btn sidebar-toggle"
      aria-label="Show chats"
      aria-expanded={app.sidebarOpen}
      onclick={() => (app.sidebarOpen = !app.sidebarOpen)}
    >
      <Icon name="menu" />
    </button>
  {/if}
  <a class="brand" href="#/">Prep Stick</a>

  <nav aria-label="Main">
    {#if app.chatAvailable}
      <a href="#/" aria-current={onChat ? 'page' : undefined}>Chat</a>
    {/if}
    <a href="#/library" aria-current={r === 'library' || r === 'article' || r === 'browse' ? 'page' : undefined}>Library</a>
    <a href="#/notes" aria-current={r === 'notes' ? 'page' : undefined}>Notes</a>
    <a href="#/documents" aria-current={r === 'documents' ? 'page' : undefined}>Documents</a>
    <a href="#/map" aria-current={r === 'map' ? 'page' : undefined}>Map</a>
  </nav>

  <div class="right">
    {#if app.chatAvailable && !app.isPhone}
      <span class="model"><ModelSwitcher compact /></span>
    {/if}
    <OfflineBadge />
    <span class="menu-wrap" bind:this={menuRoot}>
      <button
        type="button"
        class="icon-btn"
        aria-label="More"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onclick={() => (menuOpen = !menuOpen)}
      >
        <Icon name="more" />
      </button>
      {#if menuOpen}
        <div class="menu" role="menu">
          <a role="menuitem" href="#/settings" onclick={() => (menuOpen = false)}>Settings</a>
          <a role="menuitem" href="#/about" onclick={() => (menuOpen = false)}>About and licenses</a>
          {#if !app.isPhone && app.lockEnabled}
            <button role="menuitem" type="button" onclick={() => ((menuOpen = false), app.lockNow())}>
              <Icon name="lock" size={16} /> Lock now
            </button>
          {/if}
          {#if !app.isPhone}
            <!-- Only the computer running Prep Stick can quit it. -->
            <button role="menuitem" type="button" class="quit" onclick={askQuit}>
              <Icon name="power" size={16} /> Quit Prep Stick
            </button>
          {/if}
        </div>
      {/if}
    </span>
  </div>
</header>

<dialog bind:this={dialog} onclose={() => (confirmQuit = false)} aria-labelledby="quit-title">
  {#if confirmQuit}
    <h2 id="quit-title">Quit Prep Stick?</h2>
    <p>Your chats are saved on the stick. After quitting, you can remove the stick.</p>
    <div class="actions">
      <button type="button" class="btn" onclick={() => dialog?.close()}>Cancel</button>
      <button type="button" class="btn primary" onclick={doQuit}>Quit</button>
    </div>
  {/if}
</dialog>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.4rem 0.75rem;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    min-height: 56px;
    flex-wrap: wrap;
  }
  .brand {
    font-weight: 700;
    font-size: 1.1rem;
    color: var(--text);
    text-decoration: none;
    margin-right: 0.25rem;
  }
  nav {
    display: flex;
    gap: 0.25rem;
  }
  nav a {
    padding: 0.35em 0.7em;
    border-radius: 6px;
    color: var(--text);
    text-decoration: none;
  }
  nav a:hover {
    background: var(--surface-2);
  }
  nav a[aria-current='page'] {
    background: var(--accent-soft);
    font-weight: 600;
  }
  .right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .menu-wrap {
    position: relative;
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    min-width: 210px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--shadow);
    padding: 0.3rem;
    z-index: 60;
    display: flex;
    flex-direction: column;
  }
  .menu a,
  .menu button {
    display: flex;
    align-items: center;
    gap: 0.5em;
    text-align: left;
    padding: 0.55em 0.75em;
    border-radius: 6px;
    border: 0;
    background: none;
    color: var(--text);
    text-decoration: none;
  }
  .menu a:hover,
  .menu button:hover {
    background: var(--surface-2);
  }
  .menu .quit {
    color: var(--danger);
    border-top: 1px solid var(--border);
    border-radius: 0 0 6px 6px;
  }
  .sidebar-toggle {
    display: none;
  }
  dialog {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    max-width: min(420px, 92vw);
    padding: 1.25rem 1.4rem;
    box-shadow: var(--shadow);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.45);
  }
  dialog h2 {
    margin: 0 0 0.5rem;
    font-size: 1.2rem;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 1rem;
  }
  @media (max-width: 760px) {
    .sidebar-toggle {
      display: inline-flex;
    }
    .model {
      display: none;
    }
    nav {
      order: 10;
      width: 100%;
      overflow-x: auto;
    }
    .bar {
      gap: 0.4rem;
    }
  }
</style>
