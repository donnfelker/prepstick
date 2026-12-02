<script lang="ts">
  import { app } from './lib/app.svelte';
  import Header from './components/Header.svelte';
  import ChatPage from './pages/ChatPage.svelte';
  import LibraryPage from './pages/LibraryPage.svelte';
  import ReaderPage from './pages/ReaderPage.svelte';
  import DocumentsPage from './pages/DocumentsPage.svelte';
  import SettingsPage from './pages/SettingsPage.svelte';
  import AboutPage from './pages/AboutPage.svelte';
  import LibraryOnly from './pages/LibraryOnly.svelte';
  import BrowsePage from './pages/BrowsePage.svelte';
  import PairPage from './pages/PairPage.svelte';
  import NotesPage from './pages/NotesPage.svelte';
  import LockScreen from './pages/LockScreen.svelte';
  import { browseHref } from './lib/links';
  import RestartPanel from './components/RestartPanel.svelte';

  const route = $derived(app.route);
  const warning = $derived(app.status?.profile_warning ?? null);
  const lan = $derived(app.status?.lan);
</script>

{#if app.stopped}
  <div class="full">
    <section class="box signal" role="status">
      <div class="signal-bar"><span class="stat"><span class="sq" aria-hidden="true"></span>Shut down</span><span>Status // Offline</span></div>
      <div class="signal-body">
        <h1>Prep Stick has stopped</h1>
        <p class="muted">You can close this tab and remove the stick. Your chats are saved on the stick.</p>
        <RestartPanel />
      </div>
    </section>
  </div>
{:else if app.pairRequired}
  <PairPage />
{:else if !app.status}
  <div class="full">
    <div class="box" role="status" aria-live="polite">
      <h1>Starting Prep Stick</h1>
      {#if app.statusFailures >= 5}
        <p class="muted">Prep Stick is not answering. It may have stopped, or the stick was removed.</p>
        <RestartPanel />
      {:else}
        <p>Loading the model, this can take up to a minute on the first start.</p>
        <div class="progress indeterminate" role="progressbar" aria-label="Starting"><div></div></div>
      {/if}
    </div>
  </div>
{:else if app.locked}
  <LockScreen />
{:else}
  <div class="shell">
    <a class="skip" href="#main" onclick={(e) => { e.preventDefault(); document.getElementById('main')?.focus(); }}>Skip to content</a>
    <Header />
    {#if warning && !app.profileWarningDismissed}
      <div class="banner notice" role="alert">
        <span>{warning}</span>
        <button type="button" class="btn small" onclick={() => (app.profileWarningDismissed = true)}>Dismiss</button>
      </div>
    {/if}
    {#if lan?.enabled && lan.client === 'computer'}
      <div class="banner notice lan" role="status">
        <span>
          Phone access is on{#if lan.url}&nbsp;at <strong>{lan.url}</strong>{/if}. Paired phones on this Wi-Fi can use
          Prep Stick.
        </span>
        <a class="btn small" href="#/settings">Phone access settings</a>
      </div>
    {/if}
    {#if app.connectionLost}
      <div class="banner lost" role="alert">
        <span class="stat"><span class="sq" aria-hidden="true"></span>Connection lost</span>
        <span>Prep Stick stopped or the stick was removed. <RestartPanel variant="line" /></span>
      </div>
    {/if}
    <div class="content">
      {#if route.name === 'home' || route.name === 'chat'}
        {#if app.chatAvailable}
          <ChatPage chatId={route.name === 'chat' ? route.id : null} />
        {:else}
          <main class="scroll" id="main" tabindex="-1"><LibraryOnly /></main>
        {/if}
      {:else if route.name === 'notes'}
        <main id="main" tabindex="-1" class="notes-main">
          <NotesPage id={route.id} />
        </main>
      {:else if route.name === 'map'}
        <main id="main" tabindex="-1" class="map-main">
          <!-- MapLibre is large, so the map page loads only when opened. -->
          {#await import('./pages/MapPage.svelte')}
            <p class="map-loading" role="status">Loading the map…</p>
          {:then m}
            <m.default focus={route} />
          {:catch}
            <p class="map-loading" role="alert">The map could not be loaded.</p>
          {/await}
        </main>
      {:else}
        <main class="scroll" id="main" tabindex="-1">
          {#if route.name === 'library'}
            <LibraryPage q={route.q} />
          {:else if route.name === 'browse'}
            {#key browseHref(route)}
              <BrowsePage loc={route} />
            {/key}
          {:else if route.name === 'article'}
            {#key route.id}
              <ReaderPage id={route.id} passage={route.passage} />
            {/key}
          {:else if route.name === 'documents'}
            <DocumentsPage />
          {:else if route.name === 'settings'}
            <SettingsPage />
          {:else if route.name === 'about'}
            <AboutPage />
          {:else}
            <div class="page">
              <h1>Page not found</h1>
              <p><a href="#/">Go to the start page</a></p>
            </div>
          {/if}
        </main>
      {/if}
    </div>
  </div>
{/if}

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .content {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .content > :global(*) {
    flex: 1;
    min-height: 0;
  }
  .scroll {
    overflow-y: auto;
  }
  main:focus {
    outline: none;
  }
  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin: 0.5rem 0.75rem 0;
  }
  .banner {
    margin: 0.75rem 1rem 0;
    font-size: 16px;
  }
  .banner.lost {
    justify-content: flex-start;
    gap: 1.5rem;
    padding: 0.85rem 1.1rem;
    background: var(--panel);
    border: 1px solid var(--danger);
    border-radius: var(--radius);
  }
  .stat {
    display: inline-flex;
    align-items: center;
    gap: 0.6rem;
    flex: none;
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--danger);
  }
  .sq {
    width: 8px;
    height: 8px;
    background: var(--danger);
  }
  .full {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 1rem;
  }
  .box {
    max-width: 520px;
    width: 100%;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 1.75rem 2rem;
  }
  .box h1 {
    margin: 0 0 0.75rem;
    font-size: 2.6rem;
  }
  /* Stopped screen: red bracket corners (Signal.dc.html). */
  .signal {
    position: relative;
    max-width: 780px;
    padding: 0;
    background:
      linear-gradient(var(--danger), var(--danger)) top left / 18px 2px,
      linear-gradient(var(--danger), var(--danger)) top left / 2px 18px,
      linear-gradient(var(--danger), var(--danger)) top right / 18px 2px,
      linear-gradient(var(--danger), var(--danger)) top right / 2px 18px,
      linear-gradient(var(--danger), var(--danger)) bottom left / 18px 2px,
      linear-gradient(var(--danger), var(--danger)) bottom left / 2px 18px,
      linear-gradient(var(--danger), var(--danger)) bottom right / 18px 2px,
      linear-gradient(var(--danger), var(--danger)) bottom right / 2px 18px,
      var(--panel);
    background-repeat: no-repeat;
  }
  .signal-bar {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    padding: 1rem 2rem;
    border-bottom: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .signal-body {
    padding: 1.75rem 2rem 2rem;
  }
  .signal h1 {
    font-size: clamp(2.2rem, 6vw, 3.3rem);
    line-height: 1;
  }
  .skip {
    position: absolute;
    left: -9999px;
    top: 0;
    z-index: 100;
    background: var(--panel);
    padding: 0.5rem 1rem;
  }
  .skip:focus {
    left: 0.5rem;
    top: 0.5rem;
  }
  .map-main {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .map-main > :global(*) {
    flex: 1;
    min-height: 0;
  }
  .notes-main {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .notes-main > :global(*) {
    flex: 1;
    min-height: 0;
  }
  .map-loading {
    padding: 1.5rem;
  }
</style>
