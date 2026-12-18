<script lang="ts">
  import type { UiMessage } from '../lib/chat.svelte';
  import Markdown from './Markdown.svelte';
  import SourcesList from './SourcesList.svelte';
  import Icon from './Icon.svelte';
  import { copyText } from '../lib/clipboard';
  import {
    GENERAL_ANSWER_WARNING,
    HIGH_RISK_NOTICE,
    MAP_SOURCE_LABEL,
    PHOTO_NOTICE,
    checkStageText,
    isGeneralAnswer,
    showHighRisk,
    showPhotoNotice,
    verificationText,
  } from '../lib/answer';
  import { mapHref } from '../lib/links';
  import { mergePlaces, placeHref, placeLinkText } from '../lib/directions';
  import { photoUrl } from '../lib/photos';

  let {
    chatId = '',
    afterPhoto = false,
    message,
    isLast,
    canRegenerate,
    onregenerate,
  }: {
    chatId?: string;
    /** The question this answers had photos. */
    afterPhoto?: boolean;
    message: UiMessage;
    isLast: boolean;
    canRegenerate: boolean;
    onregenerate: () => void;
  } = $props();

  /** Stored photos once the chat has loaded them; the just-sent copies until then. */
  const photos = $derived(
    message.images?.length && chatId
      ? message.images.map((im) => ({ src: photoUrl(chatId, im.id), width: im.width, height: im.height }))
      : (message.localImages ?? []).map((src) => ({ src, width: undefined, height: undefined })),
  );

  const checked = $derived(message.streaming ? null : verificationText(message.verification));
  let copied = $state(false);
  async function copy() {
    copied = await copyText(message.content);
    setTimeout(() => (copied = false), 1500);
  }
</script>

<article class="msg {message.role}" aria-label={message.role === 'user' ? 'You said' : 'Prep Stick answered'}>
  {#if message.role === 'user'}
    <div class="user-col">
      <p class="who label" aria-hidden="true">You</p>
      {#if photos.length}
        <div class="photos">
          {#each photos as p, i (p.src)}
            <img src={p.src} width={p.width} height={p.height} alt="Photo {i + 1} you sent" loading="lazy" />
          {/each}
        </div>
      {/if}
      {#if message.content}<div class="bubble">{message.content}</div>{/if}
    </div>
  {:else}
    <div class="answer">
      <p class="who label" aria-hidden="true">Prep Stick</p>
      {#if message.toolLabel}
        <p class="tool" role="status"><span class="dot" aria-hidden="true"></span>{message.toolLabel}</p>
      {/if}
      {#if message.content}
        <div class="text" class:replacing={message.replacing}>
          <Markdown source={message.content} />
        </div>
      {:else if message.streaming && !message.toolLabel && !message.check}
        <p class="tool" role="status"><span class="dot" aria-hidden="true"></span>Thinking</p>
      {/if}
      {#if message.streaming && message.content && !message.check}<span class="caret" aria-hidden="true"></span>{/if}
      {#if message.streaming && message.check}
        <p class="checking" role="status" aria-live="polite">
          <span class="spinner" aria-hidden="true"></span>{checkStageText(message.check)}
        </p>
      {/if}

      {#if message.status === 'stopped'}
        <p class="state">Stopped. The answer above is incomplete.</p>
      {:else if message.status === 'error'}
        <p class="state error-box" role="alert">
          Something went wrong{message.errorMessage ? `: ${message.errorMessage}` : '.'}
        </p>
      {/if}

      {#if message.places?.length}
        <div class="mapsource" role="note" aria-label={MAP_SOURCE_LABEL}>
          <p class="label"><Icon name="map" size={16} />{MAP_SOURCE_LABEL}</p>
          <ul class="places">
            {#each mergePlaces(message.places) as place, i (i)}
              <li>
                <a class="btn small" href={placeHref(place, mapHref)}>{placeLinkText(place)}</a>
              </li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if message.verification?.status === 'unverified' && checked}
        <p class="general unverified" role="note"><Icon name="alert" size={16} />{checked}</p>
      {/if}

      {#if showPhotoNotice(message, afterPhoto)}
        <p class="general photo" role="note"><Icon name="alert" size={16} />{PHOTO_NOTICE}</p>
      {/if}

      {#if showHighRisk(message)}
        <p class="general" role="note"><Icon name="alert" size={16} />{HIGH_RISK_NOTICE}</p>
      {/if}

      {#if isGeneralAnswer(message)}
        <p class="general" role="note"><Icon name="alert" size={16} />{GENERAL_ANSWER_WARNING}</p>
      {/if}

      <SourcesList sources={message.sources ?? []} />

      {#if (message.verification?.status === 'verified' || message.verification?.status === 'guarded') && checked}
        <p class="verified"><Icon name="shield" size={14} />{checked}</p>
      {/if}

      {#if !message.streaming}
        <div class="tools">
          {#if message.content}
            <button type="button" class="btn small" onclick={copy} aria-label="Copy answer">
              <Icon name="copy" size={14} />{copied ? 'Copied' : 'Copy'}
            </button>
          {/if}
          {#if isLast && canRegenerate}
            <button type="button" class="btn small" onclick={onregenerate}>
              <Icon name="refresh" size={14} />{message.status === 'error' ? 'Try again' : 'Regenerate'}
            </button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</article>

<style>
  .msg {
    margin: 0 0 1.75rem;
  }
  .who {
    margin: 0 0 0.45rem;
    font-size: 11px;
  }
  .user {
    display: flex;
    justify-content: flex-end;
  }
  .user-col {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 0.4rem;
    max-width: 85%;
  }
  .photos {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.4rem;
  }
  .photos img {
    max-width: min(260px, 100%);
    max-height: 260px;
    width: auto;
    height: auto;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .bubble {
    background: var(--raised);
    border: 0;
    border-radius: var(--radius);
    padding: 0.75rem 1.1rem;
    font-size: 17px;
    max-width: 100%;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .answer {
    max-width: 820px;
    font-size: 17px;
  }
  .answer .who {
    padding-bottom: 0.5rem;
    border-bottom: 1px solid var(--line);
    margin-bottom: 0.8rem;
  }
  .tool {
    display: flex;
    align-items: center;
    gap: 0.5em;
    color: var(--muted);
    margin: 0 0 0.5rem;
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 0;
    background: var(--caution);
    animation: pulse 1.2s ease-in-out infinite;
    flex-shrink: 0;
  }
  @keyframes pulse {
    50% {
      opacity: 0.25;
    }
  }
  .caret {
    display: inline-block;
    width: 0.5em;
    height: 1em;
    background: var(--text-muted);
    vertical-align: text-bottom;
    animation: pulse 1s steps(2) infinite;
  }
  .text.replacing {
    opacity: 0.45;
    text-decoration: line-through;
    text-decoration-color: var(--text-muted);
    transition: opacity 0.2s;
  }
  .checking {
    display: flex;
    align-items: center;
    gap: 0.55em;
    margin: 0.8rem 0 0;
    padding: 0 0.75rem;
    min-height: 32px;
    width: fit-content;
    border: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--caution);
  }
  .spinner {
    width: 12px;
    height: 12px;
    border: 2px solid var(--line-strong);
    border-top-color: var(--caution);
    border-radius: 0;
    animation: spin 0.9s linear infinite;
    flex-shrink: 0;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation-duration: 3s;
    }
  }
  .verified {
    display: flex;
    align-items: center;
    gap: 0.4em;
    margin: 0.8rem 0 0;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--ok);
  }
  .state {
    margin: 0.6rem 0 0;
    font-size: 0.92rem;
    color: var(--text-muted);
  }
  .state.error-box {
    color: var(--text);
  }
  .general {
    display: flex;
    gap: 0.5em;
    align-items: flex-start;
    margin: 0.9rem 0 0;
    padding: 0.7rem 0.9rem;
    font-size: 15px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line);
    border-top: 3px solid var(--caution);
    border-radius: var(--radius);
  }
  .general :global(svg) {
    color: var(--caution);
  }
  .general.photo {
    font-weight: 600;
  }
  .general :global(svg) {
    flex-shrink: 0;
    margin-top: 0.15em;
  }
  .tools {
    display: flex;
    gap: 0.4rem;
    margin-top: 0.8rem;
  }
  .mapsource {
    margin: 0.7rem 0 0;
  }
  .mapsource .label {
    display: flex;
    gap: 0.45em;
    align-items: center;
    margin: 0;
    font-size: 0.92rem;
    color: var(--text-muted);
  }
  .places {
    list-style: none;
    padding: 0;
    margin: 0.4rem 0 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }
</style>
