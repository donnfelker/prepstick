<script lang="ts">
  import Icon from './Icon.svelte';
  import { addPhotos, MAX_PHOTOS, PHOTO_COUNT_ERROR, toJpegDataUrl } from '../lib/photos';

  let {
    streaming,
    disabled = false,
    disabledReason = '',
    vision = false,
    onsend,
    onstop,
  }: {
    streaming: boolean;
    disabled?: boolean;
    disabledReason?: string;
    /** The model can read photos: show the photo buttons. */
    vision?: boolean;
    onsend: (text: string, photos: string[]) => void;
    onstop: () => void;
  } = $props();

  let text = $state('');
  /** Picked photos as JPEG data URLs, ready to send. */
  let photos = $state<string[]>([]);
  let photoError = $state<string | null>(null);
  let preparing = $state(false);
  let ta: HTMLTextAreaElement;
  let pickInput = $state<HTMLInputElement>();
  let cameraInput = $state<HTMLInputElement>();

  const canSend = $derived(!streaming && !disabled && !preparing && (text.trim().length > 0 || photos.length > 0));

  function submit() {
    if (!canSend) return;
    onsend(text.trim(), photos);
    text = '';
    photos = [];
    photoError = null;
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

  async function onpick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = '';
    if (!files.length) return;
    photoError = null;
    preparing = true;
    try {
      const ready: string[] = [];
      for (const f of files.slice(0, MAX_PHOTOS)) {
        try {
          ready.push(await toJpegDataUrl(f));
        } catch (err) {
          photoError = err instanceof Error ? err.message : String(err);
        }
      }
      const r = addPhotos(photos, ready);
      photos = r.photos;
      if (r.overflow || files.length > MAX_PHOTOS) photoError = PHOTO_COUNT_ERROR;
    } finally {
      preparing = false;
    }
  }

  function remove(i: number) {
    photos = photos.filter((_, j) => j !== i);
    photoError = null;
  }
</script>

{#if vision && (photos.length || preparing || photoError)}
  <div class="photos" aria-label="Photos to send">
    {#each photos as src, i (src)}
      <figure class="thumb">
        <img {src} alt="Photo {i + 1} to send" />
        <button type="button" class="remove" aria-label="Remove photo {i + 1}" onclick={() => remove(i)}>
          <Icon name="close" size={14} />
        </button>
      </figure>
    {/each}
    {#if preparing}<p class="muted small" role="status">Preparing photo...</p>{/if}
    {#if photoError}<p class="small error-text" role="alert">{photoError}</p>{/if}
  </div>
{/if}
<form
  class="composer"
  onsubmit={(e) => {
    e.preventDefault();
    submit();
  }}
>
  {#if vision}
    <!-- File inputs work without a secure context, so this also works on a phone over Wi-Fi. -->
    <input
      bind:this={pickInput}
      class="visually-hidden"
      type="file"
      accept="image/*"
      multiple
      tabindex="-1"
      aria-hidden="true"
      onchange={onpick}
    />
    <input
      bind:this={cameraInput}
      class="visually-hidden"
      type="file"
      accept="image/*"
      capture="environment"
      tabindex="-1"
      aria-hidden="true"
      onchange={onpick}
    />
    <button
      type="button"
      class="btn icon-only"
      aria-label="Add a photo"
      title="Add a photo"
      disabled={disabled || streaming || photos.length >= MAX_PHOTOS}
      onclick={() => pickInput?.click()}
    >
      <Icon name="image" size={18} />
    </button>
    <button
      type="button"
      class="btn icon-only camera"
      aria-label="Take a photo"
      title="Take a photo"
      disabled={disabled || streaming || photos.length >= MAX_PHOTOS}
      onclick={() => cameraInput?.click()}
    >
      <Icon name="camera" size={18} />
    </button>
  {/if}
  <label for="composer-input" class="visually-hidden">Message</label>
  <textarea
    id="composer-input"
    bind:this={ta}
    bind:value={text}
    rows="1"
    placeholder={disabled ? disabledReason : photos.length ? 'Ask about the photo (optional)' : 'Ask a question'}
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
    <button type="submit" class="btn primary" disabled={!canSend} aria-label="Send (Enter)">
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
    min-width: 0;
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
  .icon-only {
    min-width: 48px;
    padding: 0 0.7rem;
    justify-content: center;
  }
  /* The camera button is for phones and tablets; a laptop's file picker covers it. */
  @media (hover: hover) and (pointer: fine) {
    .camera {
      display: none;
    }
  }
  .stop {
    border-color: var(--text);
  }
  .photos {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    margin: 0 0 0.5rem;
  }
  .thumb {
    position: relative;
    margin: 0;
  }
  .thumb img {
    display: block;
    width: 72px;
    height: 72px;
    object-fit: cover;
    border-radius: 8px;
    border: 1px solid var(--border);
  }
  .remove {
    position: absolute;
    top: -8px;
    right: -8px;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    cursor: pointer;
  }
  .small {
    font-size: 0.85rem;
    margin: 0;
  }
  .error-text {
    color: var(--danger, var(--text));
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
