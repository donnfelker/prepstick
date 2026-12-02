import { describe, expect, it } from 'vitest';
import { renderMarkdown } from './markdown';

describe('renderMarkdown', () => {
  it('renders basic markdown', () => {
    const html = renderMarkdown('**bold** and `code`');
    expect(html).toContain('<strong>bold</strong>');
    expect(html).toContain('<code>code</code>');
  });

  it('strips scripts, event handlers, and javascript: links', () => {
    const html = renderMarkdown(
      '<script>alert(1)</script><p onclick="alert(2)">hi</p>\n\n[x](javascript:alert(3)) <a href="data:text/html,hi">d</a>',
    );
    expect(html).not.toContain('<script');
    expect(html).not.toContain('onclick');
    expect(html).not.toMatch(/href="javascript:/i);
    expect(html).not.toContain('data:text');
    expect(html).toContain('hi');
  });

  it('never loads remote images or iframes', () => {
    const html = renderMarkdown('![a cat](https://example.com/cat.png) <img src="https://x/y.png"> <iframe src="https://x"></iframe>');
    expect(html).not.toMatch(/<img|<iframe/);
    expect(html).toContain('[image: a cat, https://example.com/cat.png]');
  });

  it('rewrites prep:// links to reader routes', () => {
    const html = renderMarkdown('See [the passage](prep://library/readygov-water#2).');
    expect(html).toContain('href="#/library/readygov-water?p=2"');
    expect(html).not.toContain('prep://');
    expect(html).not.toContain('target=');
  });

  it('drops malformed prep:// links', () => {
    const html = renderMarkdown('[bad](prep://library/../../etc#1)');
    expect(html).not.toContain('href');
  });

  it('marks external links to open outside the app with no referrer', () => {
    const html = renderMarkdown('[CDC](https://www.cdc.gov/)');
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
  });

  it('wraps code blocks and escapes their content', () => {
    const html = renderMarkdown('```html\n<b>x</b>\n```');
    expect(html).toContain('class="code-block"');
    expect(html).toContain('&lt;b&gt;x&lt;/b&gt;');
    expect(html).toContain('class="language-html"');
  });
});
