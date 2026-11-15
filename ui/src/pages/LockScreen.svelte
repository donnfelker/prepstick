<script lang="ts">
  // Shown instead of the app while the passphrase lock is locked.
  // The computer unlocks here; a phone can only wait for the computer.
  import { api, ApiError } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let passphrase = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);
  let input = $state<HTMLInputElement>();

  $effect(() => {
    input?.focus();
  });

  async function unlock(e: SubmitEvent) {
    e.preventDefault();
    if (!passphrase || busy) return;
    busy = true;
    error = null;
    try {
      await api.unlock(passphrase);
      passphrase = '';
      await app.unlocked();
    } catch (err) {
      error =
        err instanceof ApiError && err.code === 'wrong_passphrase'
          ? 'That passphrase is not right. Check Caps Lock and try again.'
          : err instanceof Error
            ? err.message
            : String(err);
      passphrase = '';
      input?.focus();
    } finally {
      busy = false;
    }
  }
</script>

<div class="full">
  <div class="box">
    <h1>Prep Stick is locked</h1>
    {#if app.isPhone}
      <p>Your chats, notes and pins are locked with a passphrase.</p>
      <p>Unlock Prep Stick on the computer it is running on. This page opens again by itself after that.</p>
    {:else}
      <p>Your chats, notes and map pins are locked with your passphrase.</p>
      <form onsubmit={unlock}>
        <label for="unlock-pass">Passphrase</label>
        <input
          id="unlock-pass"
          type="password"
          autocomplete="current-password"
          bind:this={input}
          bind:value={passphrase}
          disabled={busy}
        />
        {#if error}<p class="error-box" role="alert">{error}</p>{/if}
        <button type="submit" class="btn primary" disabled={busy || !passphrase}>
          {busy ? 'Unlocking...' : 'Unlock'}
        </button>
      </form>
      <p class="muted small">
        A lost passphrase cannot be recovered. Without it, the chats, notes and pins on this stick cannot be opened, by
        you or by anyone else. Documents you added and the library are not locked.
      </p>
      <p class="small"><button type="button" class="link" onclick={() => app.quit()}>Quit Prep Stick</button></p>
    {/if}
  </div>
</div>

<style>
  .full {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 1rem;
  }
  .box {
    position: relative;
    max-width: 480px;
    width: 100%;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 0;
    padding: 1.75rem;
  }
  /* Field Kit bracket corners: a panel the user must read. */
  .box::before,
  .box::after {
    content: '';
    position: absolute;
    width: 16px;
    height: 16px;
    pointer-events: none;
  }
  .box::before {
    top: -1px;
    left: -1px;
    border-top: 2px solid var(--text);
    border-left: 2px solid var(--text);
  }
  .box::after {
    bottom: -1px;
    right: -1px;
    border-bottom: 2px solid var(--text);
    border-right: 2px solid var(--text);
  }
  h1 {
    margin: 0 0 0.5rem;
    font-size: 2.2rem;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    margin: 1rem 0;
  }
  label {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .small {
    font-size: 0.88rem;
  }
  .link {
    background: none;
    border: 0;
    padding: 0;
    color: var(--link);
    text-decoration: underline;
    cursor: pointer;
    font: inherit;
  }
</style>
