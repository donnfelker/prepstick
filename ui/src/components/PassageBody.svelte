<script lang="ts">
  // One library passage: its markdown text with the pictures kept from the original
  // page placed between paragraphs (docs/api.md "Library originals").
  import { passageSegments } from '../lib/originals';
  import type { PassageImage } from '../lib/types';
  import Markdown from './Markdown.svelte';

  let { text, images = [], pack = null }: { text: string; images?: PassageImage[]; pack?: string | null } = $props();

  const segments = $derived(passageSegments(text, images, pack));
</script>

{#each segments as s, i (i)}
  {#if s.kind === 'text'}
    <Markdown source={s.text} />
  {:else}
    <figure class="pic">
      <img src={s.src} alt={s.alt} loading="lazy" decoding="async" />
    </figure>
  {/if}
{/each}

<style>
  .pic {
    margin: 0.75rem 0;
  }
  .pic img {
    display: block;
    max-width: 100%;
    max-height: 70vh;
    height: auto;
    border-radius: var(--radius);
    background: #fff;
  }
  @media print {
    .pic img {
      max-height: 12cm;
      break-inside: avoid;
    }
  }
</style>
