<script lang="ts">
  import { app } from '../lib/app.svelte';

  let { compact = false }: { compact?: boolean } = $props();
  let error = $state<string | null>(null);

  const status = $derived(app.status);
  const models = $derived(status?.models ?? []);
  const engine = $derived(status?.engine);
  const current = $derived(
    engine && (engine.state === 'loading' || engine.state === 'ready') ? engine.model_id : (status?.active_model?.id ?? ''),
  );

  async function change(e: Event) {
    const id = (e.currentTarget as HTMLSelectElement).value;
    if (!id || id === current) return;
    error = null;
    try {
      await app.switchModel(id);
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }
</script>

{#if models.length > 0}
  <label class="switcher" class:compact>
    <span class={compact ? 'visually-hidden' : ''}>Model</span>
    <select value={current} onchange={change} disabled={app.engineBusy} aria-describedby={error ? 'model-err' : undefined}>
      {#each models as m (m.id)}
        <option value={m.id}>{m.display_name}{m.id === current ? ' (active)' : ''}</option>
      {/each}
    </select>
  </label>
  {#if error}<span id="model-err" class="err" role="alert">{error}</span>{/if}
{/if}

<style>
  .switcher {
    display: inline-flex;
    align-items: center;
    gap: 0.5em;
  }
  .compact select {
    max-width: 200px;
    min-height: 36px;
    padding: 0.2em 2.4em 0.2em 0.85em;
    background-color: transparent;
    border-color: var(--line);
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .err {
    color: var(--danger);
    font-size: 0.85rem;
  }
</style>
