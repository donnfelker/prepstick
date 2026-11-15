<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from './Icon.svelte';
  import { api } from '../lib/api';
  import { addPhotos, MAX_PHOTOS, PHOTO_COUNT_ERROR, toJpegDataUrl } from '../lib/photos';
  import { canRecordLive, clock, fileNameFor, insertTranscript, LiveRecorder, MAX_RECORD_SECONDS, toWav16k } from '../lib/voice';

  let {
    streaming,
    disabled = false,
    disabledReason = '',
    vision = false,
    voice = false,
    onsend,
    onstop,
  }: {
    streaming: boolean;
    disabled?: boolean;
    disabledReason?: string;
    /** The model can read photos: show the photo buttons. */
    vision?: boolean;
    /** The speech engine is on this stick: show the microphone. */
    voice?: boolean;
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

  // Voice input. On 127.0.0.1 the browser records live; on a phone over Wi-Fi (no secure
  // context) the phone's own recorder is opened through a file input.
  const live = canRecordLive();
  let voiceState = $state<'idle' | 'recording' | 'transcribing'>('idle');
  let voiceError = $state<string | null>(null);
  let elapsed = $state(0);
  let voiceInput = $state<HTMLInputElement>();
  let recorder: LiveRecorder | null = null;
  let tick: ReturnType<typeof setInterval> | null = null;

  const canSend = $derived(
    !streaming && !disabled && !preparing && voiceState === 'idle' && (text.trim().length > 0 || photos.length > 0),
  );

  function stopTick() {
    if (tick) clearInterval(tick);
    tick = null;
  }

  async function onmic() {
    voiceError = null;
    if (voiceState === 'recording') return finishRecording();
    if (voiceState !== 'idle') return;
    if (!live) {
      voiceInput?.click();
      return;
    }
    const r = new LiveRecorder();
    try {
      await r.start(() => void finishRecording());
    } catch (e) {
      voiceError = e instanceof Error ? e.message : String(e);
      return;
    }
    recorder = r;
    elapsed = 0;
    voiceState = 'recording';
    tick = setInterval(() => {
      elapsed = (performance.now() - r.startedAt) / 1000;
    }, 250);
  }

  async function finishRecording() {
    const r = recorder;
    if (!r || voiceState !== 'recording') return;
    recorder = null;
    stopTick();
    voiceState = 'transcribing';
    const blob = await r.stop();
    if (!blob) {
      voiceState = 'idle';
      voiceError = 'Nothing was recorded. Try again.';
      return;
    }
    await transcribe(blob);
  }

  function cancelRecording() {
    recorder?.cancel();
    recorder = null;
    stopTick();
    if (voiceState === 'recording') voiceState = 'idle';
    ta?.focus();
  }

  async function onvoicefile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    voiceError = null;
    voiceState = 'transcribing';
    await transcribe(file);
  }

  /** Recording to text, into the composer. The user reads it and sends it themselves. */
  async function transcribe(blob: Blob) {
    try {
      const wav = await toWav16k(blob);
      const upload = wav ?? blob;
      const r = await api.transcribe(upload, fileNameFor(upload));
      text = insertTranscript(text, r.text);
      queueMicrotask(() => {
        resize();
        ta?.focus();
        ta?.setSelectionRange(text.length, text.length);
      });
    } catch (e) {
      voiceError = e instanceof Error ? e.message : String(e);
    } finally {
      voiceState = 'idle';
    }
  }

  onDestroy(() => {
    recorder?.cancel();
    stopTick();
  });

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
    } else if (e.key === 'Escape' && voiceState === 'recording') {
      e.preventDefault();
      cancelRecording();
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
{#if voice && (voiceState !== 'idle' || voiceError)}
  <div class="voice-status">
    {#if voiceState === 'recording'}
      <p class="small" role="status">
        <span class="rec-dot" aria-hidden="true"></span>
        Listening {clock(elapsed)} of {clock(MAX_RECORD_SECONDS)}. Press the microphone again when you are done.
      </p>
      <button type="button" class="btn small-btn" onclick={cancelRecording}>Cancel</button>
    {:else if voiceState === 'transcribing'}
      <p class="small muted" role="status">Turning speech into text...</p>
    {/if}
    {#if voiceError}<p class="small error-text" role="alert">{voiceError}</p>{/if}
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
  {#if voice}
    {#if !live}
      <!-- No microphone API without a secure context (a phone over Wi-Fi): the phone's own
           recorder, through a file input, which works on plain http. -->
      <input
        bind:this={voiceInput}
        class="visually-hidden"
        type="file"
        accept="audio/*"
        capture
        tabindex="-1"
        aria-hidden="true"
        onchange={onvoicefile}
      />
    {/if}
    <button
      type="button"
      class="btn icon-only mic"
      class:recording={voiceState === 'recording'}
      aria-label={voiceState === 'recording' ? 'Stop recording and turn it into text' : 'Speak your question'}
      aria-pressed={voiceState === 'recording'}
      title={voiceState === 'recording' ? 'Stop recording' : 'Speak your question'}
      disabled={(disabled && !streaming) || voiceState === 'transcribing'}
      onclick={onmic}
    >
      <Icon name={voiceState === 'recording' ? 'stop' : 'mic'} size={18} />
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
      Send <Icon name="send" size={18} />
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
    padding: 0.75em 1em;
    border-radius: var(--radius);
    border: 1px solid var(--line-strong);
    background: var(--panel);
    font-size: 17px;
  }
  textarea:focus {
    border-color: var(--muted);
  }
  .composer .btn {
    min-height: 50px;
  }
  .icon-only {
    background: var(--panel);
    border-color: var(--line);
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
  .mic.recording {
    border-color: var(--danger, var(--text));
    color: var(--danger, var(--text));
  }
  .voice-status {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    margin: 0 0 0.5rem;
  }
  .rec-dot {
    display: inline-block;
    width: 0.6em;
    height: 0.6em;
    margin-right: 0.3em;
    border-radius: 0;
    background: var(--danger, currentColor);
    vertical-align: 0.05em;
  }
  .small-btn {
    min-height: 32px;
    padding: 0.2rem 0.7rem;
    font-size: 0.85rem;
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
    border-radius: var(--radius);
    border: 1px solid var(--line);
  }
  .remove {
    position: absolute;
    top: -8px;
    right: -8px;
    width: 28px;
    height: 28px;
    border-radius: var(--radius);
    border: 1px solid var(--line-strong);
    background: var(--panel);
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
    margin: 0.55rem 0.1rem 0;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
  }
  @media (max-width: 760px) {
    .keys {
      display: none;
    }
  }
  /* A phone with photo, camera and microphone buttons: the text box gets its own row,
     the buttons sit under it with Send on the right. */
  @media (max-width: 520px) {
    .composer:has(.mic) {
      flex-wrap: wrap;
    }
    .composer:has(.mic) textarea {
      order: -1;
      flex-basis: 100%;
    }
    .composer:has(.mic) .primary,
    .composer:has(.mic) .stop {
      margin-left: auto;
    }
  }
</style>
