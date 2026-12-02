<script lang="ts">
  // Settings panel on the computer: set, change, or remove the passphrase lock, and the
  // auto-lock time. Contract: docs/api.md "Passphrase lock".
  import { api, ApiError } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import type { LockStatus } from '../lib/types';

  let lock = $state<LockStatus | null>(null);
  let error = $state<string | null>(null);
  let done = $state<string | null>(null);
  let busy = $state(false);

  // Set
  let pass1 = $state('');
  let pass2 = $state('');
  let minutes = $state(15);
  let understood = $state(false);
  // Change and remove
  let mode = $state<'none' | 'change' | 'remove'>('none');
  let current = $state('');
  let next1 = $state('');
  let next2 = $state('');

  const min = $derived(lock?.min_passphrase_chars ?? 8);

  async function load() {
    try {
      lock = await api.lock();
      if (lock.auto_lock_minutes !== null) minutes = lock.auto_lock_minutes;
    } catch (e) {
      error = message(e);
    }
  }
  void load();

  function message(e: unknown): string {
    if (e instanceof ApiError && e.code === 'wrong_passphrase') return 'That passphrase is not right.';
    return e instanceof Error ? e.message : String(e);
  }

  function label(m: number): string {
    return m === 0 ? 'Never' : `After ${m} minutes without use`;
  }

  async function run(f: () => Promise<LockStatus>, ok: string) {
    busy = true;
    error = null;
    done = null;
    try {
      lock = await f();
      done = ok;
      pass1 = pass2 = current = next1 = next2 = '';
      understood = false;
      mode = 'none';
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
      app.pollNow();
    }
  }

  function setUp(e: SubmitEvent) {
    e.preventDefault();
    if (pass1.length < min) return void (error = `Use at least ${min} characters.`);
    if (pass1 !== pass2) return void (error = 'The two passphrases are not the same.');
    void run(() => api.lockSetup(pass1, minutes), 'Passphrase set. Your chats, notes and pins are now locked with it.');
  }

  function change(e: SubmitEvent) {
    e.preventDefault();
    if (next1.length < min) return void (error = `Use at least ${min} characters.`);
    if (next1 !== next2) return void (error = 'The two new passphrases are not the same.');
    void run(() => api.lockChange(current, next1), 'Passphrase changed.');
  }

  function remove(e: SubmitEvent) {
    e.preventDefault();
    void run(() => api.lockRemove(current), 'Passphrase removed. Chats, notes and pins are stored without a lock again.');
  }

  function setMinutes(m: number) {
    minutes = m;
    if (lock?.enabled) void run(() => api.lockSettings(m), 'Auto-lock saved.');
  }
</script>

<section class="card" aria-labelledby="lock-title">
  <h2 id="lock-title">Passphrase lock</h2>
  {#if error}<p class="error-box" role="alert">{error}</p>{/if}
  {#if done}<p class="ok" role="status">{done}</p>{/if}

  <div class="what">
    <p>
      <strong>Locked with the passphrase:</strong> chat titles and messages, photos sent in chats, the sources and map
      places saved with answers, notes, and map pins (with your "I'm here" spot).
    </p>
    <p class="muted small">
      Text and photos saved before you set the lock may stay readable on the stick's flash memory, even after Prep Stick
      locks them, because the memory moves old data around instead of erasing it. Set the lock before you write anything
      private.
    </p>
    <p>
      <strong>Not locked:</strong> documents you add (the files and their search index), settings, the list of paired
      phones, and the library and maps. Someone with the stick can still see how many chats and notes there are and when
      they were written.
    </p>
  </div>

  {#if !lock}
    <p class="muted">Loading...</p>
  {:else if !lock.enabled}
    <p class="notice">
      There is no way to recover a lost passphrase. If you forget it, your chats, photos, notes and pins are gone for
      good. Prep Stick cannot reset it and there is no back door.
    </p>
    <form onsubmit={setUp}>
      <label for="lock-p1">New passphrase (at least {min} characters; a few words you will remember work well)</label>
      <input id="lock-p1" type="password" autocomplete="new-password" bind:value={pass1} disabled={busy} />
      <label for="lock-p2">Type it again</label>
      <input id="lock-p2" type="password" autocomplete="new-password" bind:value={pass2} disabled={busy} />
      <label for="lock-min">Lock by itself</label>
      <select id="lock-min" bind:value={minutes} disabled={busy}>
        {#each lock.auto_lock_choices as m (m)}<option value={m}>{label(m)}</option>{/each}
      </select>
      <label class="row">
        <input type="checkbox" bind:checked={understood} disabled={busy} />
        <span>I understand that a lost passphrase cannot be recovered.</span>
      </label>
      <button type="submit" class="btn primary" disabled={busy || !understood || !pass1 || !pass2}>
        {busy ? 'Locking your data...' : 'Set passphrase'}
      </button>
    </form>
  {:else}
    <p>
      The lock is on. Prep Stick asks for the passphrase each time it starts. Unlock it on this computer; phones wait
      until it is unlocked here.
    </p>
    <label for="lock-min2">Lock by itself</label>
    <select id="lock-min2" value={minutes} disabled={busy} onchange={(e) => setMinutes(Number((e.currentTarget as HTMLSelectElement).value))}>
      {#each lock.auto_lock_choices as m (m)}<option value={m}>{label(m)}</option>{/each}
    </select>
    <div class="actions">
      <button type="button" class="btn" disabled={busy} onclick={() => app.lockNow()}>Lock now</button>
      <button type="button" class="btn" disabled={busy} onclick={() => ((mode = mode === 'change' ? 'none' : 'change'), (error = null))}>
        Change passphrase
      </button>
      <button type="button" class="btn danger" disabled={busy} onclick={() => ((mode = mode === 'remove' ? 'none' : 'remove'), (error = null))}>
        Remove passphrase
      </button>
    </div>

    {#if mode === 'change'}
      <form onsubmit={change}>
        <label for="lock-cur">Current passphrase</label>
        <input id="lock-cur" type="password" autocomplete="current-password" bind:value={current} disabled={busy} />
        <label for="lock-n1">New passphrase (at least {min} characters)</label>
        <input id="lock-n1" type="password" autocomplete="new-password" bind:value={next1} disabled={busy} />
        <label for="lock-n2">Type the new one again</label>
        <input id="lock-n2" type="password" autocomplete="new-password" bind:value={next2} disabled={busy} />
        <p class="muted small">The new passphrase cannot be recovered either.</p>
        <button type="submit" class="btn primary" disabled={busy || !current || !next1 || !next2}>Change passphrase</button>
      </form>
    {:else if mode === 'remove'}
      <form onsubmit={remove}>
        <p>Removing the passphrase stores your chats, notes and pins on the stick without a lock. Anyone with the stick can read them.</p>
        <label for="lock-rm">Passphrase</label>
        <input id="lock-rm" type="password" autocomplete="current-password" bind:value={current} disabled={busy} />
        <button type="submit" class="btn danger" disabled={busy || !current}>Remove passphrase</button>
      </form>
    {/if}
  {/if}
</section>

<style>
  h2 {
    margin: 0 0 0.6rem;
    font-size: 1.35rem;
  }
  .what p {
    margin: 0 0 0.5rem;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    margin-top: 0.75rem;
    max-width: 30rem;
  }
  form label {
    font-weight: 600;
  }
  form label.row {
    font-weight: 400;
    display: flex;
    gap: 0.5rem;
    align-items: flex-start;
    margin: 0.3rem 0;
  }
  form button {
    align-self: flex-start;
  }
  select {
    max-width: 30rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
  .small {
    font-size: 0.88rem;
  }
  .ok {
    border: 1px solid var(--line);
    border-top: 3px solid var(--ok);
    background: var(--panel);
    border-radius: var(--radius);
    padding: 0.6rem 0.9rem;
  }
  #lock-min2 {
    display: block;
    margin-top: 0.3rem;
  }
</style>
