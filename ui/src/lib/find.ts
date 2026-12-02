// "Find in this article": wrap matches in <mark class="find-hit"> and remove them again.
// Works on any browser (no CSS Highlight API needed). Only text inside `root` is touched.

const MARK_CLASS = 'find-hit';
const SKIP = new Set(['SCRIPT', 'STYLE', 'BUTTON', 'TEXTAREA', 'INPUT']);

/** Remove every mark added by `markMatches`, restoring the original text nodes. */
export function clearMatches(root: HTMLElement) {
  const parents = new Set<Node>();
  for (const m of Array.from(root.querySelectorAll(`mark.${MARK_CLASS}`))) {
    const parent = m.parentNode;
    if (!parent) continue;
    parent.replaceChild(document.createTextNode(m.textContent ?? ''), m);
    parents.add(parent);
  }
  for (const p of parents) p.normalize();
}

/**
 * Mark every case-insensitive match of `term` in `root` and return the marks in
 * document order. Clears earlier marks first. A blank term only clears.
 */
export function markMatches(root: HTMLElement, term: string): HTMLElement[] {
  clearMatches(root);
  const needle = term.trim().toLowerCase();
  if (!needle) return [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode(n) {
      for (let el = n.parentElement; el && el !== root; el = el.parentElement) {
        if (SKIP.has(el.tagName) || el.classList.contains('no-find')) return NodeFilter.FILTER_REJECT;
      }
      return n.nodeValue && n.nodeValue.toLowerCase().includes(needle)
        ? NodeFilter.FILTER_ACCEPT
        : NodeFilter.FILTER_REJECT;
    },
  });
  const nodes: Text[] = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) nodes.push(n as Text);

  const marks: HTMLElement[] = [];
  for (const node of nodes) {
    const text = node.nodeValue ?? '';
    const lower = text.toLowerCase();
    const frag = document.createDocumentFragment();
    let at = 0;
    for (let i = lower.indexOf(needle); i !== -1; i = lower.indexOf(needle, i + needle.length)) {
      if (i > at) frag.appendChild(document.createTextNode(text.slice(at, i)));
      const mark = document.createElement('mark');
      mark.className = MARK_CLASS;
      mark.textContent = text.slice(i, i + needle.length);
      frag.appendChild(mark);
      marks.push(mark);
      at = i + needle.length;
    }
    if (at < text.length) frag.appendChild(document.createTextNode(text.slice(at)));
    node.parentNode?.replaceChild(frag, node);
  }
  return marks;
}

export interface TocEntry {
  id: string;
  text: string;
  level: number;
}

/** Headings inside `root` (h1 to h4), given ids `toc-<n>` so they can be scrolled to. */
export function collectHeadings(root: HTMLElement): TocEntry[] {
  const out: TocEntry[] = [];
  root.querySelectorAll<HTMLElement>('h1, h2, h3, h4').forEach((h, i) => {
    const text = (h.textContent ?? '').trim();
    if (!text) return;
    h.id = `toc-${i}`;
    out.push({ id: h.id, text, level: Number(h.tagName.slice(1)) });
  });
  return out;
}
