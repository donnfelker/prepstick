<script lang="ts">
  import Icon from './Icon.svelte';

  let {
    streaming,
    disabled = false,
    disabledReason = '',
    onsend,
    onstop,
  }: {
    streaming: boolean;
    disabled?: boolean;
    disabledReason?: string;
    onsend: (text: string) => void;
    onstop: () => void;
  } = $props();

  let text = $state('');
  let ta: HTMLTextAreaElement;

  function submit() {
    const t = text.trim();
    if (!t || streaming || disabled) return;
    onsend(t);
    text = '';
    queueMicrotask(resize);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      submit();
    } else if (e.key === 'Escape' && streaming) {
      e.preventDefault();
      onstop();
    }
  }

  function resize() {
    if (!ta) return;
    ta.style.height = 'auto';
    ta.style.height = Math.min(ta.scrollHeight, 220) + 'px';
  }
</script>

<form
  class="composer"
  onsubmit={(e) => {
    e.preventDefault();
    submit();
  }}
>
  <label for="composer-input" class="visually-hidden">Message</label>
  <textarea
    id="composer-input"
    bind:this={ta}
    bind:value={text}
    rows="1"
    placeholder={disabled ? disabledReason : 'Ask a question'}
    {onkeydown}
    oninput={resize}
    aria-describedby="composer-help"
    disabled={disabled && !streaming}
  ></textarea>
  {#if streaming}
    <button type="button" class="btn stop" onclick={onstop} aria-label="Stop answer (Esc)">
      <Icon name="stop" size={16} /> Stop
    </button>
  {:else}
    <button type="submit" class="btn primary" disabled={disabled || !text.trim()} aria-label="Send (Enter)">
      <Icon name="send" size={16} /> Send
    </button>
  {/if}
</form>
<p id="composer-help" class="help">
  Answers can be wrong and are not professional advice. <span class="keys">Enter sends, Shift+Enter adds a line, Esc stops.</span>
</p>

<style>
  .composer {
    display: flex;
    gap: 0.5rem;
    align-items: flex-end;
  }
  textarea {
    flex: 1;
    resize: none;
    min-height: 48px;
    max-height: 220px;
    line-height: 1.45;
    padding: 0.7em 0.9em;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .composer .btn {
    min-height: 48px;
  }
  .stop {
    border-color: var(--text);
  }
  .help {
    margin: 0.35rem 0.2rem 0;
    font-size: 0.8rem;
    color: var(--text-muted);
  }
  @media (max-width: 760px) {
    .keys {
      display: none;
    }
  }
</style>
