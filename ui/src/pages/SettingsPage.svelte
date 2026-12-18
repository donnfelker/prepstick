<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { formatBytes } from '../lib/clipboard';
  import type { Theme } from '../lib/types';
  import EngineStatus from '../components/EngineStatus.svelte';
  import PhoneAccess from '../components/PhoneAccess.svelte';
  import LockSettings from '../components/LockSettings.svelte';
  import { modelDetails } from '../lib/modelDetails';

  let error = $state<string | null>(null);
  let saved = $state(false);

  const settings = $derived(app.settings);
  const status = $derived(app.status);
  const engine = $derived(status?.engine);
  const details = $derived(modelDetails(status?.models ?? []));
  const activeId = $derived(
    engine && (engine.state === 'loading' || engine.state === 'ready') ? engine.model_id : (status?.active_model?.id ?? null),
  );

  async function save(patch: Parameters<typeof app.saveSettings>[0]) {
    error = null;
    saved = false;
    try {
      await app.saveSettings(patch);
      saved = true;
      setTimeout(() => (saved = false), 1500);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  async function pick(id: string) {
    if (id === activeId) return;
    error = null;
    try {
      await app.switchModel(id);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  const themes: { value: Theme; label: string }[] = [
    { value: 'dark', label: 'Night' },
    { value: 'light', label: 'Day' },
    { value: 'system', label: 'Match this computer' },
  ];
</script>

<div class="page">
  <h1>Settings</h1>
  {#if error}<p class="error-box" role="alert">{error}</p>{/if}
  <p class="visually-hidden" aria-live="polite">{saved ? 'Saved' : ''}</p>

  {#if app.isPhone}
    <section class="card">
      <p>
        This phone is paired{#if status?.lan?.device}&nbsp;as <strong>{status.lan.device.name}</strong>{/if}. Settings,
        the model, and phone access are changed on the computer running Prep Stick.
      </p>
      <p class="muted small">To unpair this phone, remove it in Settings, Phone access on that computer.</p>
      {#if app.lockEnabled}
        <p class="muted small">
          Chats, notes and pins are locked with a passphrase. When Prep Stick locks, unlock it on the computer.
        </p>
      {/if}
    </section>
  {:else}
  <section class="card">
    <fieldset>
      <legend>Theme</legend>
      {#each themes as t (t.value)}
        <label class="row">
          <input
            type="radio"
            name="theme"
            value={t.value}
            checked={(settings?.theme ?? 'dark') === t.value}
            onchange={() => save({ theme: t.value })}
          />
          {t.label}
        </label>
      {/each}
    </fieldset>
  </section>

  {#if app.chatAvailable && status}
    <section class="card">
      <fieldset>
        <legend>Model</legend>
        <p class="muted small">Only models this computer has enough memory for are listed. Switching takes up to a minute.</p>
        {#each status.models as m (m.id)}
          <label class="row model">
            <input
              type="radio"
              name="model"
              value={m.id}
              checked={m.id === activeId}
              disabled={app.engineBusy}
              onchange={() => pick(m.id)}
            />
            <span>
              <strong>{m.display_name}</strong>
              {#if m.id === activeId}<span class="tag">Active</span>{/if}
              <span class="muted small block">
                {m.tier === 'large' ? 'Large' : 'Standard'} · {formatBytes(m.size_bytes)} · {m.license}
              </span>
            </span>
          </label>
        {/each}
      </fieldset>
      {#if engine && engine.state !== 'ready'}
        <div class="engine"><EngineStatus {engine} /></div>
      {/if}
    </section>

    {#if details.length > 0}
      <section class="card" aria-labelledby="model-details-title">
        <h2 id="model-details-title">Model details</h2>
        <p class="muted small">Scout and Ranger are Prep Stick's names for open-weight models made by other companies.</p>
        <dl>
          {#each details as d (d.id)}<dt>{d.name}</dt><dd>{d.baseModel} · {d.license}</dd>{/each}
        </dl>
        <p class="muted small">File names, sizes and SHA-256 checksums are on <a href="#/about">About and licenses</a>.</p>
      </section>
    {/if}

    <section class="card">
      <label class="row toggle">
        <input
          type="checkbox"
          checked={settings?.cache_model_locally ?? false}
          onchange={(e) => save({ cache_model_locally: (e.currentTarget as HTMLInputElement).checked })}
        />
        <span>
          <strong>Copy the model to this computer for faster starts</strong>
          <span class="muted small block">
            Uses about {status.active_model ? formatBytes(status.active_model.size_bytes) : 'a few GB'} of space on this
            computer. Your chats still stay on the stick. Takes effect the next time Prep Stick starts.
          </span>
        </span>
      </label>
    </section>
  {/if}

  <LockSettings />

  <PhoneAccess />
  {/if}
</div>

<style>
  section {
    margin-bottom: 1.25rem;
    padding-top: 1rem;
    border-top: 1px solid var(--line);
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
  }
  legend {
    font-family: var(--display);
    font-weight: 700;
    font-size: 1.35rem;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    margin-bottom: 0.5rem;
  }
  h2 {
    font-size: 1.35rem;
    margin: 0 0 0.5rem;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(5rem, 8rem) minmax(0, 1fr);
    gap: 0.3rem 1rem;
    margin: 0 0 0.5rem;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: 0.6rem;
    padding: 0.35rem 0;
  }
  .row input {
    margin-top: 0.3rem;
    width: 18px;
    height: 18px;
    flex-shrink: 0;
    accent-color: var(--accent);
  }
  .small {
    font-size: 0.88rem;
  }
  .block {
    display: block;
  }
  .tag {
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--ok);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 0.1em 0.5em;
    margin-left: 0.4em;
  }
  .engine :global(.panel) {
    margin: 1rem 0 0;
    box-shadow: none;
  }
</style>
