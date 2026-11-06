<script lang="ts">
  import ArticleView from '../components/ArticleView.svelte';
  import Icon from '../components/Icon.svelte';

  let { id, passage }: { id: string; passage: number | null } = $props();

  function back() {
    if (history.length > 1) history.back();
    else location.hash = '#/library';
  }
</script>

<div class="page">
  <button type="button" class="btn small back" onclick={back}><Icon name="back" size={16} /> Back</button>
  <ArticleView articleId={id} {passage} />
</div>

<style>
  .back {
    margin-bottom: 1rem;
  }
</style>
