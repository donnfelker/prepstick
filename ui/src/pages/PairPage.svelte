<script lang="ts">
  // Shown on a phone that is not paired. The QR code link carries the code in the hash
  // (#/pair?code=123456), so it is filled in; the user taps Pair.
  import { api } from '../lib/api';

  function codeFromHash(): string {
    const q = location.hash.split('?', 2)[1] ?? '';
    const c = new URLSearchParams(q).get('code') ?? '';
    return /^\d{6}$/.test(c) ? c : '';
  }

  let code = $state(codeFromHash());
  let name = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const c = code.replace(/\D/g, '');
    if (c.length !== 6) {
      error = 'Type the 6-digit code shown on the computer.';
      return;
    }
    busy = true;
    error = null;
    try {
      await api.pair(c, name.trim() || undefined);
      // Start fresh as a paired phone, without the code in the address.
      location.hash = '#/';
      location.reload();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      busy = false;
    }
  }
</script>

<div class="full">
  <form class="box" onsubmit={submit}>
    <h1>Pair this phone</h1>
    <p>
      On the computer running Prep Stick, open Settings, Phone access. Scan the QR code there, or type the 6-digit code
      it shows.
    </p>
    {#if error}<p class="error-box" role="alert">{error}</p>{/if}
    <label class="field">
      <span>Code</span>
      <input
        bind:value={code}
        inputmode="numeric"
        autocomplete="one-time-code"
        pattern="[0-9]*"
        maxlength="6"
        placeholder="123456"
        aria-describedby="code-help"
        required
      />
    </label>
    <p id="code-help" class="muted small">The code works for 5 minutes and only once.</p>
    <label class="field">
      <span>Name for this phone (optional)</span>
      <input bind:value={name} maxlength="60" placeholder="For example, Sam's phone" autocomplete="off" />
    </label>
    <button type="submit" class="btn primary" disabled={busy}>{busy ? 'Pairing…' : 'Pair'}</button>
  </form>
</div>

<style>
  .full {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 1rem;
  }
  .box {
    max-width: 420px;
    width: 100%;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 1.5rem;
    box-shadow: var(--shadow);
  }
  h1 {
    margin: 0 0 0.5rem;
    font-size: 1.4rem;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    margin-top: 0.9rem;
    font-weight: 600;
  }
  .field input {
    font: inherit;
    font-weight: 400;
    padding: 0.6rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    color: inherit;
  }
  .field input[inputmode='numeric'] {
    font-size: 1.6rem;
    letter-spacing: 0.3em;
    font-variant-numeric: tabular-nums;
  }
  .small {
    font-size: 0.88rem;
    margin: 0.3rem 0 0;
  }
  button {
    margin-top: 1.2rem;
    width: 100%;
  }
</style>
