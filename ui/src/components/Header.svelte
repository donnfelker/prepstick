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
  <a class="brand" href="#/" aria-label="Prep Stick home">
    <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square" aria-hidden="true"><path d="M12 2l8 4v6c0 5-3.5 8.5-8 10-4.5-1.5-8-5-8-10V6z"></path><path d="M12 7v10M7 12h10"></path></svg>
    <span>Prep <span class="thin">Stick</span></span>
  </a>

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
      <button type="button" class="btn danger" onclick={doQuit}>Quit</button>
    </div>
  {/if}
</dialog>

<style>
  .bar {
    display: flex;
    align-items: stretch;
    gap: 1.5rem;
    padding: 0 1.25rem;
    border-bottom: 1px solid var(--line);
    background: var(--ground);
    min-height: 60px;
    flex-wrap: wrap;
  }
  .bar > :global(.icon-btn) {
    align-self: center;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    font-family: var(--display);
    font-weight: 700;
    font-size: 23px;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--text);
    text-decoration: none;
  }
  .brand svg {
    color: var(--accent);
    flex: none;
  }
  .brand .thin {
    font-weight: 600;
    color: var(--muted);
  }
  nav {
    display: flex;
    gap: 0.25rem;
  }
  nav a {
    display: flex;
    align-items: center;
    padding: 0 0.9rem;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
    color: var(--muted);
    text-decoration: none;
    font-family: var(--mono);
    font-size: 13px;
    font-weight: 500;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }
  nav a:hover {
    color: var(--text);
  }
  nav a[aria-current='page'] {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 0.6rem;
  }
  .menu-wrap {
    position: relative;
  }
  .menu-wrap > .icon-btn {
    border-color: var(--line);
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    min-width: 230px;
    background: var(--panel);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    padding: 0;
    z-index: 60;
    display: flex;
    flex-direction: column;
  }
  .menu a,
  .menu button {
    display: flex;
    align-items: center;
    gap: 0.6em;
    text-align: left;
    padding: 0.8em 1em;
    border: 0;
    border-bottom: 1px solid var(--line);
    border-radius: 0;
    background: none;
    color: var(--text);
    text-decoration: none;
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .menu > :last-child {
    border-bottom: 0;
  }
  .menu a:hover,
  .menu button:hover {
    background: var(--raised);
  }
  .menu .quit {
    color: var(--danger);
  }
  .sidebar-toggle {
    display: none;
  }
  dialog {
    border: 1px solid var(--line-strong);
    border-top: 3px solid var(--danger);
    border-radius: var(--radius);
    background: var(--panel);
    color: var(--text);
    max-width: min(460px, 92vw);
    padding: 1.4rem 1.6rem;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.6);
  }
  dialog h2 {
    margin: 0 0 0.6rem;
    font-size: 1.8rem;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 1.2rem;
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
      min-height: 44px;
    }
    .bar {
      gap: 0.5rem;
      padding: 0 0.75rem;
    }
    .brand {
      min-height: 56px;
    }
  }
</style>
