<script lang="ts">
  import { renderMarkdown } from '../lib/markdown';
  import { copyText } from '../lib/clipboard';

  let { source, class: cls = '' }: { source: string; class?: string } = $props();
  const html = $derived(renderMarkdown(source));

  // Add a copy button to each code block after render.
  function codeButtons(node: HTMLElement, _html: string) {
    const apply = () => {
      for (const block of node.querySelectorAll<HTMLElement>('.code-block')) {
        if (block.querySelector('.copy-btn')) continue;
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'copy-btn';
        btn.textContent = 'Copy';
        btn.setAttribute('aria-label', 'Copy code');
        btn.addEventListener('click', async () => {
          const code = block.querySelector('code')?.textContent ?? '';
          const ok = await copyText(code);
          btn.textContent = ok ? 'Copied' : 'Copy failed';
          setTimeout(() => (btn.textContent = 'Copy'), 1500);
        });
        block.appendChild(btn);
      }
    };
    apply();
    return { update: apply };
  }
</script>

<div class="md {cls}" use:codeButtons={html}>{@html html}</div>
