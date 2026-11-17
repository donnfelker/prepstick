<script lang="ts">
  // One end of a route: search a place, use "I'm here", or pick a point on the map.
  import { mapsApi } from '../lib/mapsApi';
  import type { Endpoint } from '../lib/directions';
  import type { Here, Place } from '../lib/types';

  let {
    label,
    value,
    here,
    picking,
    center,
    onchange,
    onpickmap,
  }: {
    label: string;
    value: Endpoint | null;
    here: Here | null;
    picking: boolean;
    center: () => { lat: number; lon: number } | null;
    onchange: (e: Endpoint | null) => void;
    onpickmap: () => void;
  } = $props();

  let query = $state('');
  let results = $state<Place[]>([]);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let ctl: AbortController | null = null;
  const uid = `pf-${Math.random().toString(36).slice(2, 9)}`;

  function onInput() {
    clearTimeout(timer);
    const q = query.trim();
    if (!q) {
      results = [];
      return;
    }
    timer = setTimeout(() => void search(q), 200);
  }

  async function search(q: string) {
    ctl?.abort();
    const c = new AbortController();
    ctl = c;
    try {
      results = await mapsApi.places(q, center() ?? undefined, 6, c.signal);
    } catch {
      if (!c.signal.aborted) results = [];
    }
  }

  function pick(p: Place) {
    results = [];
    query = '';
    onchange({ lat: p.lat, lon: p.lon, label: p.name });
  }
</script>

<div class="field">
  <span class="flabel" id={uid}>{label}</span>
  {#if value}
    <div class="chosen">
      <span class="name">{value.label}</span>
      <button type="button" class="btn small" aria-label={`Change ${label.toLowerCase()}`} onclick={() => onchange(null)}>Change</button>
    </div>
  {:else}
    <form class="search" onsubmit={(e) => { e.preventDefault(); if (results[0]) pick(results[0]); }}>
      <input type="search" aria-labelledby={uid} placeholder="Search a place" bind:value={query} oninput={onInput} autocomplete="off" />
      {#if results.length}
        <ul class="results" role="listbox" aria-label={`${label} places`}>
          {#each results as r, i (i)}
            <li role="option" aria-selected="false">
              <button type="button" onclick={() => pick(r)}>{r.name}<span class="kind">{r.kind.replace(/_/g, ' ')}{r.area ? ` · ${r.area}` : ''}</span></button>
            </li>
          {/each}
        </ul>
      {/if}
    </form>
    <div class="opts">
      {#if here}
        <button type="button" class="btn small" onclick={() => here && onchange({ lat: here.lat, lon: here.lon, label: 'I’m here' })}>I’m here</button>
      {/if}
      <button type="button" class="btn small" aria-pressed={picking} onclick={onpickmap}>Pick on map</button>
    </div>
  {/if}
</div>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    margin-bottom: 0.6rem;
  }
  .flabel {
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--text-muted);
  }
  .chosen {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .search {
    position: relative;
  }
  .search input {
    width: 100%;
  }
  .results {
    position: absolute;
    z-index: 30;
    left: 0;
    right: 0;
    top: calc(100% + 4px);
    margin: 0;
    padding: 0.25rem;
    list-style: none;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    max-height: 40vh;
    overflow-y: auto;
  }
  .results button {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    border: 0;
    background: none;
    color: var(--text);
    padding: 0.4rem 0.55rem;
    border-radius: var(--radius);
    text-align: left;
  }
  .results button:hover,
  .results button:focus-visible {
    background: var(--surface-2);
  }
  .kind {
    font-size: 0.8em;
    color: var(--text-muted);
  }
  .opts {
    display: flex;
    gap: 0.35rem;
    flex-wrap: wrap;
  }
  .opts [aria-pressed='true'] {
    background: var(--raised);
    border-color: var(--accent);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
</style>
