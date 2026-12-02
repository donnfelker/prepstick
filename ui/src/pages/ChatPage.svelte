<script lang="ts">
  import { app, navigate } from '../lib/app.svelte';
  import { api } from '../lib/api';
  import { pending } from '../lib/chat.svelte';
  import ChatSidebar from '../components/ChatSidebar.svelte';
  import ChatView from '../components/ChatView.svelte';
  import Composer from '../components/Composer.svelte';
  import EngineStatus from '../components/EngineStatus.svelte';
  import ArticleView from '../components/ArticleView.svelte';
  import Icon from '../components/Icon.svelte';
  import StaleStickNotice from '../components/StaleStickNotice.svelte';
  import { readerHref } from '../lib/links';
  import { EMPTY_STATE_LINE } from '../lib/citedAnswers';

  let { chatId = null }: { chatId?: string | null } = $props();
  let error = $state<string | null>(null);
  let creating = $state(false);

  const engine = $derived(app.status?.engine);
  const loadingModelName = $derived.by(() => {
    const e = app.status?.engine;
    if (e?.state !== 'loading') return '';
    return app.status?.models.find((m) => m.id === e.model_id)?.display_name ?? '';
  });
  // Show the loading/failed panel on the home screen; inside an open chat show history plus a banner.
  const blocking = $derived(!chatId && engine && engine.state !== 'ready');

  // Take any text queued from the home screen for this chat.
  const initialText = $derived.by(() => {
    void chatId;
    const t = pending.text;
    pending.text = null;
    return t;
  });
  const initialPhotos = $derived.by(() => {
    void chatId;
    const p = pending.photos;
    pending.photos = [];
    return p;
  });

  // An article opened by one chat should not linger over another.
  let lastChatId: string | null | undefined;
  $effect(() => {
    if (lastChatId !== undefined && lastChatId !== chatId) app.panel = null;
    lastChatId = chatId;
  });

  async function startChat(text: string, photos: string[] = []) {
    if (creating) return;
    creating = true;
    error = null;
    try {
      const chat = await api.createChat();
      pending.text = text;
      pending.photos = photos;
      await app.refreshChats();
      navigate(`#/chat/${encodeURIComponent(chat.id)}`);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      creating = false;
    }
  }

  const examples = ['How do I store drinking water for a week?', 'What should go in a basic home emergency kit?'];
</script>

<div class="layout">
  <ChatSidebar />
  <main class="main" id="main" tabindex="-1">
    {#if chatId && engine && engine.state !== 'ready'}
      <div class="banner notice" role="status">
        {#if engine.state === 'failed'}
          The model could not start: {engine.message}
        {:else}
          The model is loading{engine.state === 'loading' && typeof engine.progress === 'number'
            ? ` (${Math.round(engine.progress * 100)}%)`
            : ''}. You can read this chat while you wait.
        {/if}
      </div>
    {/if}
    {#if blocking && engine}
      <div class="center"><EngineStatus {engine} modelName={loadingModelName} /></div>
    {:else if chatId}
      {#key chatId}
        <ChatView {chatId} {initialText} {initialPhotos} />
      {/key}
    {:else}
      <div class="home">
        <div class="welcome">
          <p class="label kicker">Prep Stick // Offline field reference</p>
          <h1>Ask a question</h1>
          <p class="muted">
            Answers come from a small model running on this computer and cite passages from the offline library on the
            stick. Nothing leaves this computer.
          </p>
          <p class="cited">{EMPTY_STATE_LINE}</p>
          {#if app.status?.active_model?.small_model_notice}
            <p class="notice">
              <strong>Small model, check the source.</strong> Open the passages under each answer to confirm what it says.
            </p>
          {/if}
          <p class="lib-link">
            <a class="btn" href="#/library"><Icon name="book" size={18} /> Search or browse the library</a>
          </p>
          <ul class="examples" aria-label="Example questions">
            {#each examples as ex (ex)}
              <li>
                <button type="button" class="example" disabled={creating} onclick={() => startChat(ex)}>
                  <span class="num">{String(examples.indexOf(ex) + 1).padStart(2, '0')}</span>
                  <span class="q">{ex}</span>
                  <Icon name="arrow-right" size={18} />
                </button>
              </li>
            {/each}
          </ul>
          <StaleStickNotice built={app.status?.stick?.built} />
          {#if error}<p class="error-box" role="alert">{error}</p>{/if}
        </div>
        <div class="bottom">
          <Composer streaming={false} disabled={creating} vision={app.vision} voice={app.voice} onsend={startChat} onstop={() => {}} />
        </div>
      </div>
    {/if}
  </main>
  {#if app.panel}
    <aside class="panel" aria-label="Article">
      <div class="panel-head">
        <a class="btn small" href={readerHref(app.panel.articleId, app.panel.passage)}>Open in reader</a>
        <button type="button" class="icon-btn" aria-label="Close article" onclick={() => (app.panel = null)}>
          <Icon name="close" />
        </button>
      </div>
      <div class="panel-body">
        <ArticleView articleId={app.panel.articleId} passage={app.panel.passage} inPanel />
      </div>
    </aside>
  {/if}
</div>

<style>
  .layout {
    display: flex;
    height: 100%;
    min-height: 0;
  }
  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .main > :global(.chat) {
    flex: 1;
  }
  .banner {
    margin: 0.5rem 1rem 0;
    font-size: 0.9rem;
  }
  .center {
    flex: 1;
    overflow-y: auto;
    padding: 0 1rem;
  }
  .home {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .welcome {
    flex: 1;
    overflow-y: auto;
    max-width: 780px;
    width: 100%;
    margin: 0 auto;
    padding: 8vh 1rem 1rem;
  }
  .kicker {
    margin: 0 0 0.6rem;
  }
  .welcome h1 {
    margin: 0 0 0.9rem;
    font-size: clamp(2.6rem, 6vw, 4.2rem);
    line-height: 0.95;
  }
  .welcome > .muted {
    font-size: 17px;
    max-width: 640px;
  }
  .cited {
    margin: 0.6rem 0 0;
    font-size: 15px;
    color: var(--muted);
    max-width: 640px;
  }
  .lib-link {
    margin: 1.4rem 0;
  }
  .examples {
    list-style: none;
    padding: 0;
    margin: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--line);
  }
  .example {
    width: 100%;
    display: grid;
    grid-template-columns: 3rem minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.5rem;
    min-height: 56px;
    padding: 0.6rem 0.25rem;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    text-align: left;
    font-size: 17px;
  }
  .example:hover:not(:disabled) {
    background: var(--panel);
  }
  .example .num {
    font-family: var(--mono);
    font-size: 13px;
    color: var(--accent);
    padding-left: 0.5rem;
  }
  .example :global(svg) {
    color: var(--muted);
    margin-right: 0.5rem;
  }
  .bottom {
    border-top: 1px solid var(--line);
    padding: 0.9rem 1rem 0.9rem;
  }
  .bottom > :global(*) {
    max-width: 780px;
    margin-left: auto;
    margin-right: auto;
  }
  .panel {
    width: min(440px, 40vw);
    border-left: 1px solid var(--line);
    background: var(--ground);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .panel-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0.4rem 0.6rem 0.4rem 1.25rem;
    border-bottom: 1px solid var(--line);
  }
  .panel-body {
    overflow-y: auto;
    padding: 1rem 1.25rem;
    flex: 1;
  }
  @media (max-width: 1000px) {
    .panel {
      position: fixed;
      right: 0;
      top: 0;
      bottom: 0;
      width: min(480px, 100vw);
      z-index: 75;
      box-shadow: var(--shadow);
    }
  }
</style>
