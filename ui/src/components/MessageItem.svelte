<script lang="ts">
  import type { UiMessage } from '../lib/chat.svelte';
  import Markdown from './Markdown.svelte';
  import SourcesList from './SourcesList.svelte';
  import Icon from './Icon.svelte';
  import { copyText } from '../lib/clipboard';
  import { GENERAL_ANSWER_WARNING, MAP_SOURCE_LABEL, isGeneralAnswer } from '../lib/answer';
  import { mapHref } from '../lib/links';

  let {
    message,
    isLast,
    canRegenerate,
    onregenerate,
  }: { message: UiMessage; isLast: boolean; canRegenerate: boolean; onregenerate: () => void } = $props();

  let copied = $state(false);
  async function copy() {
    copied = await copyText(message.content);
    setTimeout(() => (copied = false), 1500);
  }
</script>

<article class="msg {message.role}" aria-label={message.role === 'user' ? 'You said' : 'Prep Stick answered'}>
  {#if message.role === 'user'}
    <div class="bubble">{message.content}</div>
  {:else}
    <div class="answer">
      {#if message.toolLabel}
        <p class="tool" role="status"><span class="dot" aria-hidden="true"></span>{message.toolLabel}</p>
      {/if}
      {#if message.content}
        <Markdown source={message.content} />
      {:else if message.streaming && !message.toolLabel}
        <p class="tool" role="status"><span class="dot" aria-hidden="true"></span>Thinking</p>
      {/if}
      {#if message.streaming && message.content}<span class="caret" aria-hidden="true"></span>{/if}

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
            {#each message.places as place, i (i)}
              <li>
                <a class="btn small" href={mapHref({ lat: place.lat, lon: place.lon, zoom: place.zoom, label: place.name })}>
                  Show {place.name} on the map
                </a>
              </li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if isGeneralAnswer(message)}
        <p class="general" role="note"><Icon name="alert" size={16} />{GENERAL_ANSWER_WARNING}</p>
      {/if}

      <SourcesList sources={message.sources ?? []} />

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
    margin: 0 0 1.25rem;
  }
  .user {
    display: flex;
    justify-content: flex-end;
  }
  .bubble {
    background: var(--accent-soft);
    border: 1px solid var(--border);
    border-radius: 14px 14px 4px 14px;
    padding: 0.6rem 0.9rem;
    max-width: 85%;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .answer {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 14px 14px 14px 4px;
    padding: 0.8rem 1rem;
  }
  .tool {
    display: flex;
    align-items: center;
    gap: 0.5em;
    color: var(--text-muted);
    font-style: italic;
    margin: 0 0 0.4rem;
    font-size: 0.92rem;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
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
    margin: 0.7rem 0 0;
    padding: 0.55rem 0.75rem;
    font-size: 0.92rem;
    background: var(--warn-bg);
    color: var(--warn-text);
    border-left: 3px solid var(--warn-border);
    border-radius: 6px;
  }
  .general :global(svg) {
    flex-shrink: 0;
    margin-top: 0.15em;
  }
  .tools {
    display: flex;
    gap: 0.4rem;
    margin-top: 0.6rem;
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
