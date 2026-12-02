import { describe, expect, it } from 'vitest';
import { SseParser, readSse } from './sse';

describe('SseParser', () => {
  it('parses events split across chunks', () => {
    const p = new SseParser();
    expect(p.push('event: delta\nda')).toEqual([]);
    expect(p.push('ta: {"text":"Hel')).toEqual([]);
    expect(p.push('lo"}\n\nevent: done\ndata: {"status":"complete"}\n\n')).toEqual([
      { event: 'delta', data: '{"text":"Hello"}' },
      { event: 'done', data: '{"status":"complete"}' },
    ]);
  });

  it('handles CRLF, comments, multi-line data, and default event name', () => {
    const p = new SseParser();
    const out = p.push(': keep-alive\r\n\r\ndata: a\r\ndata: b\r\n\r\nevent:tool\r\ndata:{"x":1}\r\n\r\n');
    expect(out).toEqual([
      { event: 'message', data: 'a\nb' },
      { event: 'tool', data: '{"x":1}' },
    ]);
  });

  it('does not split a CRLF that arrives in two chunks', () => {
    const p = new SseParser();
    expect(p.push('event: delta\r')).toEqual([]);
    expect(p.push('\ndata: {}\r\n\r\n')).toEqual([{ event: 'delta', data: '{}' }]);
  });

  it('flushes a final event without a trailing blank line', () => {
    const p = new SseParser();
    expect(p.push('event: done\ndata: {}')).toEqual([]);
    expect(p.end()).toEqual([{ event: 'done', data: '{}' }]);
  });

  it('reads a byte stream with multi-byte characters split across chunks', async () => {
    const bytes = new TextEncoder().encode('event: tool\ndata: {"label":"Searching for “water”"}\n\n');
    const cut = bytes.indexOf(0xe2) + 1; // split inside the curly quote
    const body = new ReadableStream<Uint8Array>({
      start(c) {
        c.enqueue(bytes.slice(0, cut));
        c.enqueue(bytes.slice(cut));
        c.close();
      },
    });
    const events = [];
    for await (const e of readSse(body)) events.push(e);
    expect(events).toHaveLength(1);
    expect(JSON.parse(events[0].data).label).toBe('Searching for “water”');
  });
});
