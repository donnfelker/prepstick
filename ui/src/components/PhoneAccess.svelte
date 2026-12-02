<script lang="ts">
  // Settings panel on the computer: phone access on or off, pairing code and QR code,
  // paired phones. Contract: docs/api.md "Phone access".
  import { onDestroy, onMount } from 'svelte';
  import { api } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import type { LanStatus } from '../lib/types';

  let lan = $state<LanStatus | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let address = $state('');
  let now = $state(Date.now());
  let timer: ReturnType<typeof setInterval> | undefined;
  let lastLoad = 0;

  async function load() {
    try {
      lan = await api.lan();
      if (!address && lan.address) address = lan.address;
      if (!address && lan.addresses[0]) address = lan.addresses[0].address;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
    lastLoad = Date.now();
  }

  async function run(f: () => Promise<LanStatus | void>) {
    busy = true;
    error = null;
    try {
      const next = await f();
      if (next) lan = next;
      else await load();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      await load();
    } finally {
      busy = false;
      app.pollNow();
    }
  }

  function toggle(on: boolean) {
    void run(async () => {
      const s = await api.setLan(on, on ? address || undefined : undefined);
      // Turning it on is almost always to pair a phone, so make a code right away.
      return on && s.enabled ? api.newPairingCode() : s;
    });
  }

  function changeAddress(a: string) {
    address = a;
    if (lan?.enabled) void run(async () => {
      await api.setLan(true, a);
      return api.newPairingCode();
    });
  }

  function remove(id: string, name: string) {
    if (!confirm(`Remove ${name}? It will need a new code to use Prep Stick again.`)) return;
    void run(() => api.removeDevice(id));
  }

  onMount(() => {
    void load();
    // Refresh while open: a phone pairing, a code expiring.
    timer = setInterval(() => {
      now = Date.now();
      if (lan?.enabled && now - lastLoad >= 3000) void load();
    }, 1000);
  });
  onDestroy(() => clearInterval(timer));

  const left = $derived.by(() => {
    if (!lan?.pairing) return null;
    const ms = new Date(lan.pairing.expires_at).getTime() - now;
    const s = Math.max(0, Math.round(ms / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  });

  const qrSrc = $derived(
    lan?.pairing?.qr_svg ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(lan.pairing.qr_svg)}` : null,
  );

  const ended: Record<string, string> = {
    paired: 'Phone paired. Make another code to pair one more.',
    too_many_tries: 'The code stopped working after too many wrong tries. Make a new code.',
    expired: 'The code expired. Make a new code.',
    cancelled: 'Code cancelled.',
  };

  function when(iso: string): string {
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? '' : d.toLocaleString();
  }
</script>

<section class="card" aria-labelledby="phone-access-title">
  <h2 id="phone-access-title">Phone access</h2>
  {#if error}<p class="error-box" role="alert">{error}</p>{/if}

  {#if lan}
    <label class="row toggle">
      <input type="checkbox" checked={lan.enabled} disabled={busy || lan.addresses.length === 0} onchange={(e) => toggle((e.currentTarget as HTMLInputElement).checked)} />
      <span>
        <strong>Let phones on this Wi-Fi use Prep Stick</strong>
        <span class="muted small block">
          Each phone needs a code from this page. Phone access turns off when Prep Stick quits. Traffic on the Wi-Fi is
          not encrypted, so someone else on the same network could read what a phone sends. Use it on a network you trust.
        </span>
      </span>
    </label>

    {#if lan.addresses.length === 0}
      <p class="notice">This computer is not on a Wi-Fi or wired network right now, so phones cannot reach it.</p>
    {:else if lan.addresses.length > 1}
      <label class="field">
        <span>Network</span>
        <select value={address} disabled={busy} onchange={(e) => changeAddress((e.currentTarget as HTMLSelectElement).value)}>
          {#each lan.addresses as a (a.address)}
            <option value={a.address}>{a.address} ({a.interface})</option>
          {/each}
        </select>
      </label>
    {/if}

    {#if lan.enabled}
      <p class="small">
        Address for phones: <strong class="url">{lan.url}</strong>
      </p>
      <p class="muted small">
        The first time, this computer may ask whether Prep Stick can accept incoming connections. Choose Allow (on Windows,
        allow it on private networks).
      </p>

      {#if lan.pairing}
        <div class="pairing">
          {#if qrSrc}
            <img class="qr" src={qrSrc} alt="QR code that opens Prep Stick on a phone and fills in the code" width="200" height="200" />
          {/if}
          <div>
            <p class="small">Scan with the phone's camera, or open the address above and type this code:</p>
            <p class="code" aria-label={`Code ${lan.pairing.code.split('').join(' ')}`}>{lan.pairing.code}</p>
            <p class="muted small">
              Works once. Expires in {left}. {lan.pairing.tries_left} wrong tries left.
            </p>
            <div class="actions">
              <button type="button" class="btn small" disabled={busy} onclick={() => run(() => api.newPairingCode())}>New code</button>
              <button type="button" class="btn small" disabled={busy} onclick={() => run(() => api.cancelPairingCode())}>Cancel code</button>
            </div>
          </div>
        </div>
      {:else}
        {#if lan.pairing_ended}<p class="small" role="status">{ended[lan.pairing_ended]}</p>{/if}
        <button type="button" class="btn primary" disabled={busy} onclick={() => run(() => api.newPairingCode())}>Pair a phone</button>
      {/if}
    {/if}

    <h3>Paired phones</h3>
    {#if lan.devices.length === 0}
      <p class="muted small">None yet.</p>
    {:else}
      <ul class="devices">
        {#each lan.devices as d (d.id)}
          <li>
            <span>
              <strong>{d.name}</strong>
              <span class="muted small block">Paired {when(d.created_at)}. Last used {when(d.last_seen)}.</span>
            </span>
            <button type="button" class="btn small danger" disabled={busy} onclick={() => remove(d.id, d.name)}>Remove</button>
          </li>
        {/each}
      </ul>
      <p class="muted small">A removed phone stops working at once. Paired phones stay paired the next time you turn phone access on.</p>
    {/if}
  {:else if !error}
    <p class="muted small">Loading…</p>
  {/if}
</section>

<style>
  h2 {
    font-size: 1.35rem;
    margin: 0 0 0.4rem;
  }
  h3 {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.14em;
    color: var(--muted);
    margin: 1.2rem 0 0.4rem;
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
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    margin: 0.5rem 0;
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .field select {
    font-family: var(--font);
    font-size: 17px;
    letter-spacing: normal;
    text-transform: none;
    color: var(--text);
    font-weight: 400;
    max-width: 22rem;
    padding: 0.35rem 2.4em 0.35rem 0.6rem;
  }
  .url {
    font-family: var(--mono);
    word-break: break-all;
    user-select: all;
  }
  .pairing {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem;
    align-items: flex-start;
    margin: 0.5rem 0;
  }
  .qr {
    background: #fff;
    border-radius: var(--radius);
    padding: 4px;
    width: 200px;
    height: 200px;
  }
  .code {
    font-family: var(--mono);
    color: var(--accent);
    font-size: 2rem;
    font-weight: 500;
    letter-spacing: 0.25em;
    font-variant-numeric: tabular-nums;
    margin: 0.2rem 0;
  }
  .actions {
    display: flex;
    gap: 0.5rem;
  }
  .devices {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .devices li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.75rem;
    padding: 0.45rem 0;
    border-bottom: 1px solid var(--line);
  }
</style>
