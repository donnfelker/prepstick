<script lang="ts">
  import type { EngineState } from '../lib/types';

  let { engine, modelName = '' }: { engine: EngineState; modelName?: string } = $props();
  const pct = $derived(
    engine.state === 'loading' && typeof engine.progress === 'number'
      ? Math.max(0, Math.min(100, Math.round(engine.progress * 100)))
      : null,
  );
</script>

{#if engine.state === 'failed'}
  <div class="panel" role="alert">
    <h2>Prep Stick could not start the model</h2>
    <p class="msg">{engine.message}</p>
    <p class="muted">
      You can still search and read the library. Quitting and starting Prep Stick again sometimes helps.
    </p>
    <a class="btn" href="#/library">Open the library</a>
  </div>
{:else if engine.state === 'loading' || engine.state === 'not_started'}
  <div class="panel" role="status" aria-live="polite">
    <h2>Starting Prep Stick</h2>
    <p>
      {#if engine.state === 'loading' && engine.message}
        {engine.message}{modelName ? ` (${modelName})` : ''}
      {:else}
        Loading the model, this can take up to a minute on the first start.
      {/if}
    </p>
    <div
      class="progress"
      class:indeterminate={pct === null}
      role="progressbar"
      aria-label="Loading progress"
      aria-valuemin="0"
      aria-valuemax="100"
      aria-valuenow={pct ?? undefined}
    >
      <div style:width={pct === null ? undefined : `${pct}%`}></div>
    </div>
    <p class="muted small">
      {#if pct !== null && pct > 0}{pct}% done.{/if}
      {#if engine.state === 'loading' && engine.message}This can take up to a minute on the first start.{/if}
      You can <a href="#/library">search the library</a> while you wait.
    </p>
  </div>
{/if}

<style>
  .panel {
    max-width: 520px;
    margin: 12vh auto 0;
    padding: 1.5rem;
    text-align: left;
    background: var(--panel);
    border: 1px solid var(--line);
    border-top: 3px solid var(--caution);
    border-radius: var(--radius);
  }
  h2 {
    margin: 0 0 0.6rem;
    font-size: 1.9rem;
  }
  .msg {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    background: var(--code-bg);
    border: 1px solid var(--line);
    padding: 0.6rem 0.8rem;
    border-radius: var(--radius);
    font-family: var(--mono);
    font-size: 13px;
  }
  .small {
    font-size: 0.9rem;
  }
  .progress {
    margin: 0.75rem 0;
  }
</style>
