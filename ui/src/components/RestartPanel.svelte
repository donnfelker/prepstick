<script lang="ts">
  // A warning panel people won't skip: how to start again, and that this tab is done.
  import { app } from '../lib/app.svelte';
  import { restartSteps, tabWarning } from '../lib/restart';

  const opts = $derived({ phone: app.isPhone, userAgent: typeof navigator === 'undefined' ? '' : navigator.userAgent });
</script>

<div class="restart" role="alert">
  <p class="title"><span class="icon" aria-hidden="true">!</span> This tab will not work again</p>
  <p>{tabWarning(opts)}</p>
  <p class="steps"><strong>To start again:</strong> {restartSteps(app.status?.host?.os, opts)}</p>
</div>

<style>
  .restart {
    margin-top: 1rem;
    padding: 1rem 1.1rem;
    border: 2px solid var(--warn-border);
    border-left-width: 8px;
    border-radius: 8px;
    background: var(--warn-bg);
    color: var(--warn-text);
    text-align: left;
  }
  .restart p {
    margin: 0.4rem 0 0;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin: 0 !important;
    font-size: 1.15rem;
    font-weight: 700;
  }
  .icon {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 1.6rem;
    height: 1.6rem;
    border-radius: 50%;
    background: var(--warn-border);
    color: var(--warn-bg);
    font-weight: 800;
  }
  .steps {
    font-size: 1.05rem;
  }
</style>
