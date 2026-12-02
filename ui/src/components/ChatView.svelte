<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { session, type ChatSession } from '../lib/chat.svelte';
  import MessageItem from './MessageItem.svelte';
  import Composer from './Composer.svelte';
  import CitedAnswersCard from './CitedAnswersCard.svelte';
  import { tick } from 'svelte';

  let {
    chatId,
    initialText = null,
    initialPhotos = [],
  }: { chatId: string; initialText?: string | null; initialPhotos?: string[] } = $props();

  const s: ChatSession = $derived(session(chatId));
  let scroller: HTMLElement;
  let stick = true;

  const smallModel = $derived(app.status?.active_model?.small_model_notice === true);
  const ready = $derived(app.engineReady);

  // Send text typed on the home screen once the chat exists.
  let sentInitial = false;
  $effect(() => {
    if ((initialText || initialPhotos.length) && !sentInitial && s.loaded) {
      sentInitial = true;
      void s.send(initialText ?? '', initialPhotos);
    }
  });

  // Follow the stream unless the user scrolled up.
  $effect(() => {
    const last = s.messages.at(-1);
    void last?.content;
    void last?.toolLabel;
    void s.messages.length;
    if (stick) void tick().then(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  function onscroll() {
    stick = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && s.streaming) s.stop();
  }

  $effect(() => {
    void chatId;
    stick = true;
    void tick().then(() => document.getElementById('composer-input')?.focus());
  });
</script>

<svelte:window onkeydown={onWindowKey} />

<div class="chat">
  <div class="scroll" bind:this={scroller} {onscroll}>
    <div class="inner" aria-live="off">
      <CitedAnswersCard />
      {#if smallModel}
        <p class="notice small-model">
          <strong>Small model, check the source.</strong> Open the passages under each answer to confirm what it says.
        </p>
      {/if}
      {#if !s.loaded}
        <p class="muted" role="status">Opening chat...</p>
      {:else if s.loadError}
        <p class="error-box" role="alert">{s.loadError}</p>
      {/if}
      {#each s.messages as m, i (m.id)}
        <MessageItem
          {chatId}
          afterPhoto={!!(s.messages[i - 1]?.images?.length || s.messages[i - 1]?.localImages?.length)}
          message={m}
          isLast={i === s.messages.length - 1}
          canRegenerate={ready && !s.streaming}
          onregenerate={() => s.regenerate()}
        />
      {/each}
    </div>
  </div>
  <div class="bottom">
    <Composer
      streaming={s.streaming}
      disabled={!ready}
      disabledReason="The model is loading. You can type once it is ready."
      vision={app.vision}
      voice={app.voice}
      onsend={(t, photos) => {
        stick = true;
        void s.send(t, photos);
      }}
      onstop={() => s.stop()}
    />
  </div>
</div>

<style>
  .chat {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    min-height: 0;
  }
  .inner {
    max-width: 780px;
    margin: 0 auto;
    padding: 1rem 1rem 0.5rem;
  }
  .small-model {
    font-size: 0.9rem;
    margin: 0 0 1rem;
  }
  .bottom {
    border-top: 1px solid var(--border);
    background: var(--bg);
    padding: 0.6rem 1rem 0.7rem;
  }
  .bottom > :global(*) {
    max-width: 780px;
    margin-left: auto;
    margin-right: auto;
  }
</style>
