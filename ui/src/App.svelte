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
  import { restartHint } from './lib/restart';

  const route = $derived(app.route);
  const warning = $derived(app.status?.profile_warning ?? null);
  const lan = $derived(app.status?.lan);
  const restart = $derived(
    restartHint(app.status?.host?.os, { phone: app.isPhone, userAgent: typeof navigator === 'undefined' ? '' : navigator.userAgent }),
  );
</script>

{#if app.stopped}
  <div class="full">
    <div class="box" role="status">
      <h1>Prep Stick has stopped</h1>
      <p>Prep Stick has stopped. You can close this tab and remove the stick.</p>
      <p>{restart}</p>
    </div>
  </div>
{:else if app.pairRequired}
  <PairPage />
{:else if !app.status}
  <div class="full">
    <div class="box" role="status" aria-live="polite">
      <h1>Starting Prep Stick</h1>
      {#if app.statusFailures >= 5}
        <p>Prep Stick is not answering. It may have stopped, or the stick was removed.</p>
        <p>{restart}</p>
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
      <div class="banner error-box" role="alert">
        Lost contact with Prep Stick. It may have stopped, or the stick was removed. {restart}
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
  .full {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 1rem;
  }
  .box {
    max-width: 460px;
    width: 100%;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 1.75rem;
    box-shadow: var(--shadow);
  }
  .box h1 {
    margin: 0 0 0.5rem;
    font-size: 1.4rem;
  }
  .skip {
    position: absolute;
    left: -9999px;
    top: 0;
    z-index: 100;
    background: var(--surface);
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
