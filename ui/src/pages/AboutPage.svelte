<script lang="ts">
  import { api } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { mapsApi } from '../lib/mapsApi';
  import type { About, MapPacks } from '../lib/types';
  import Markdown from '../components/Markdown.svelte';
  import { UPDATES_HOST } from '../lib/staleStick';

  let about = $state<About | null>(null);
  let error = $state<string | null>(null);
  api
    .about()
    .then((a) => (about = a))
    .catch((e) => (error = e instanceof Error ? e.message : String(e)));

  // Map credits: maps/ATTRIBUTION.md plus each region's own credits (docs/api.md, "Maps").
  // The OpenStreetMap license (ODbL) asks for a way to find where the map data comes from.
  let maps = $state<MapPacks | null>(null);
  let mapsChecked = $state(false);
  mapsApi
    .packs()
    .then((m) => (maps = m))
    .catch(() => (maps = null))
    .finally(() => (mapsChecked = true));
  const mapCredits = $derived(maps?.attribution_md?.trim() ?? '');
  const hasMaps = $derived((maps?.regions.length ?? 0) > 0);

  const s = $derived(app.status);
</script>

<div class="page">
  <h1>{s?.product ?? 'Prep Stick'}</h1>
  <p class="label stick-line">
    Version {s?.stick?.version ?? s?.version ?? 'unknown'}{#if s?.stick?.built}&nbsp;·&nbsp;Built {s.stick.built}{/if}
  </p>

  <section class="card">
    <h2>Updates</h2>
    <p>
      Prep Stick never goes online, so it can't check for updates. Newer versions may be at
      <span class="mono">{UPDATES_HOST}</span>.
    </p>
  </section>

  <section class="card">
    <h2>About</h2>
    <p>
      Prep Stick runs a small AI model and an offline reference library from this stick. It makes no internet
      connections. Your chats and documents stay on the stick.
    </p>
    <p><strong>Answers can be wrong and are not professional advice.</strong> Check the cited passages.</p>
    {#if s}
      <p class="muted small">
        {#if s.active_model}Model: {s.active_model.display_name} ({s.active_model.license}).{/if}
        This computer: {s.host.os}, {s.host.arch}, {(s.host.total_ram_bytes / 1024 ** 3).toFixed(1)} GB memory.
      </p>
    {/if}
  </section>

  {#if error}<p class="error-box" role="alert">{error}</p>{/if}

  <section class="card">
    <h2>Software and model licenses</h2>
    {#if about && about.licenses.length === 0}
      <p class="muted">No license files were found on the stick.</p>
    {/if}
    {#each about?.licenses ?? [] as l (l.name)}
      <details>
        <summary><strong>{l.name}</strong> <span class="muted">{l.license}</span></summary>
        <pre>{l.text}</pre>
      </details>
    {/each}
  </section>

  <section class="card">
    <h2>Library sources and licenses</h2>
    {#if about?.library_licenses_md}
      <Markdown source={about.library_licenses_md} />
    {:else if about}
      <p class="muted">The library license file was not found on the stick.</p>
    {/if}
  </section>

  <section class="card">
    <h2>Map sources and licenses</h2>
    {#if mapCredits}
      <Markdown source={mapCredits} />
    {:else if hasMaps}
      <p>
        Map data © OpenStreetMap contributors, available under the Open Database License (ODbL) 1.0. The license
        text is listed above as OpenStreetMap-ODbL-1.0.
      </p>
    {:else if mapsChecked}
      <p class="muted">No map packs were found on the stick.</p>
    {/if}
  </section>
</div>

<style>
  section {
    margin-bottom: 1rem;
  }
  h2 {
    font-size: 1.4rem;
    margin: 0 0 0.5rem;
  }
  details {
    border-top: 1px solid var(--line);
    padding: 0.4rem 0;
  }
  summary {
    cursor: pointer;
    padding: 0.2rem 0;
  }
  pre {
    white-space: pre-wrap;
    font-family: var(--mono);
    font-size: 0.8rem;
    max-height: 360px;
    overflow: auto;
    background: var(--code-bg);
    border: 1px solid var(--line);
    padding: 0.75rem;
    border-radius: var(--radius);
  }
  .small {
    font-size: 0.88rem;
  }
  .stick-line {
    margin: 0 0 1rem;
  }
  .mono {
    font-family: var(--mono);
  }
</style>
