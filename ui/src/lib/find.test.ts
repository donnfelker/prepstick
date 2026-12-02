import { describe, expect, it } from 'vitest';
import { clearMatches, collectHeadings, markMatches } from './find';

function root(html: string): HTMLElement {
  const el = document.createElement('div');
  el.innerHTML = html;
  return el;
}

describe('markMatches', () => {
  it('marks every match without case and clears back to the original', () => {
    const el = root('<p>Boil water. <strong>Water</strong> stays safe.</p><p>No match here</p>');
    const before = el.innerHTML;
    const marks = markMatches(el, 'WATER');
    expect(marks.map((m) => m.textContent)).toEqual(['water', 'Water']);
    expect(el.querySelectorAll('mark.find-hit').length).toBe(2);
    clearMatches(el);
    expect(el.innerHTML).toBe(before);
    expect(el.querySelector('p')!.childNodes.length).toBe(3);
  });
  it('finds several matches in one text node and skips buttons', () => {
    const el = root('<p>aa aa aa</p><button>aa</button><div class="no-find">aa</div>');
    expect(markMatches(el, 'aa').length).toBe(3);
    expect(markMatches(el, '  ').length).toBe(0);
    expect(el.querySelectorAll('mark').length).toBe(0);
  });
});

describe('collectHeadings', () => {
  it('lists headings and gives them ids', () => {
    const el = root('<h2>Before</h2><p>x</p><h3>During</h3><h2> </h2>');
    expect(collectHeadings(el)).toEqual([
      { id: 'toc-0', text: 'Before', level: 2 },
      { id: 'toc-1', text: 'During', level: 3 },
    ]);
    expect(el.querySelector('h3')!.id).toBe('toc-1');
  });
});
