<script lang="ts">
  // How to start again (Field Kit, docs/design/field-kit/Signal.dc.html).
  // "steps": the numbered list on a full screen. "line": one sentence for the in-app banner.
  import { app } from '../lib/app.svelte';
  import { restartHint, restartStepList } from '../lib/restart';

  let { variant = 'steps' }: { variant?: 'steps' | 'line' } = $props();

  const opts = $derived({ phone: app.isPhone, userAgent: typeof navigator === 'undefined' ? '' : navigator.userAgent });
  const steps = $derived(restartStepList(app.status?.host?.os, opts));
</script>

{#if variant === 'line'}
  <span>{restartHint(app.status?.host?.os, opts)}</span>
{:else}
  <div class="restart">
    <p class="label">To start again</p>
    <ol>
      {#each steps as step, i (step.action)}
        <li>
          <span class="num">{String(i + 1).padStart(2, '0')}</span>
          <span class="action">{step.action}</span>
          <span class="detail">{step.detail}</span>
        </li>
      {/each}
    </ol>
  </div>
{/if}

<style>
  .restart {
    margin-top: 1.4rem;
  }
  .label {
    margin: 0 0 0.6rem;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--line);
  }
  li {
    display: grid;
    grid-template-columns: 3rem 13rem minmax(0, 1fr);
    align-items: baseline;
    gap: 0.25rem;
    padding: 0.9rem 0;
    border-bottom: 1px solid var(--line);
  }
  .num {
    font-family: var(--mono);
    font-size: 14px;
    color: var(--accent);
  }
  .action {
    font-family: var(--display);
    font-weight: 700;
    font-size: 20px;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .detail {
    font-size: 16px;
    line-height: 1.5;
  }
  @media (max-width: 560px) {
    li {
      grid-template-columns: 2.5rem minmax(0, 1fr);
    }
    .detail {
      grid-column: 2;
    }
  }
</style>
