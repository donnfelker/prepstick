// Dev-only mock of the Prep Stick server (docs/api.md), as a Vite dev-server plugin.
//
// Env:
//   PREPSTICK_MOCK_LIBRARY_ONLY=1  library-only host (no model, no chat)
//   PREPSTICK_MOCK_FAIL=1          engine fails to start
//   PREPSTICK_MOCK_LOAD_MS=6000    length of the startup loading phase
//   PREPSTICK_MOCK_WARNING=1       show a profile warning

import type { Plugin } from 'vite';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { Readable } from 'node:stream';
import { randomUUID } from 'node:crypto';
import { answerFor, articles, licensesMd, models, packs, softwareLicenses, type MockArticle } from './data.ts';
import { browseRoute, generatedArticle } from './browse.ts';
import type { LanStatus } from '../src/lib/types.ts';

type Json = object;

interface Chat {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
}
interface Msg {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  sources: unknown[];
  created_at: string;
  status: 'complete' | 'stopped' | 'error';
  verification?: { status: string; attempts: number } | null;
  high_risk?: boolean;
}

export function createMockState(env: NodeJS.ProcessEnv = process.env) {
  const libraryOnly = env.PREPSTICK_MOCK_LIBRARY_ONLY === '1';
  const fail = env.PREPSTICK_MOCK_FAIL === '1';
  const loadMs = Number(env.PREPSTICK_MOCK_LOAD_MS ?? 6000);
  const hostTier = libraryOnly ? 'library_only' : 'large';
  const runnable = libraryOnly ? [] : models;

  const state = {
    startedAt: Date.now(),
    loadStart: Date.now() + 800, // brief not_started phase first
    modelId: libraryOnly ? null : (models[0].id as string | null),
    settings: { model_id: null as string | null, cache_model_locally: false, theme: 'system' },
    chats: [] as Chat[],
    messages: new Map<string, Msg[]>(),
    documents: [] as { info: Record<string, unknown>; article: MockArticle }[],
    lastHeartbeat: 0,
  };

  // Seed one chat so the list is not empty.
  const seedId = randomUUID();
  const t0 = new Date(Date.now() - 3600_000).toISOString();
  state.chats.push({ id: seedId, title: 'Storing water', created_at: t0, updated_at: t0 });
  state.messages.set(seedId, [
    { id: randomUUID(), role: 'user', content: 'How should I store water?', sources: [], created_at: t0, status: 'complete' },
    {
      id: randomUUID(),
      role: 'assistant',
      content: answerFor('water').text,
      sources: [source('readygov-water', 1)],
      created_at: t0,
      status: 'complete',
    },
  ]);

  function engine() {
    if (libraryOnly) return { state: 'no_model' };
    const now = Date.now();
    if (now < state.loadStart) return { state: 'not_started' };
    const elapsed = now - state.loadStart;
    if (elapsed < loadMs) {
      const progress = Math.min(0.99, elapsed / loadMs);
      return {
        state: 'loading',
        model_id: state.modelId,
        progress,
        message: progress < 0.15 ? 'Checking the model file' : 'Loading the model into memory',
      };
    }
    if (fail) {
      return {
        state: 'failed',
        message:
          'The model file did not pass its check. Get a fresh copy at https://example.invalid/prepstick/repair (copy this address into a browser on a computer with internet).',
      };
    }
    return { state: 'ready', model_id: state.modelId, backend: 'metal', base_url: 'http://127.0.0.1:0' };
  }

  function activeModel() {
    return models.find((m) => m.id === state.modelId) ?? null;
  }

  function status() {
    return {
      product: 'Prep Stick',
      version: '0.1.0-mock',
      offline: true,
      engine: engine(),
      host: {
        os: 'macos',
        arch: 'aarch64',
        os_version: '15.0',
        cpu_brand: 'Mock CPU',
        cpu_features: { avx2: false, neon: true },
        total_ram_bytes: libraryOnly ? 6 * 1024 ** 3 : 16 * 1024 ** 3,
        unified_memory: true,
        gpus: [],
      },
      host_tier: hostTier,
      active_model: activeModel(),
      models: runnable,
      library: { packs },
      // PREPSTICK_MOCK_STALE=1 shows the stale-stick notice on the home screen.
      stick: { version: '0.1.0-mock', built: env.PREPSTICK_MOCK_STALE === '1' ? '2025-11-15' : '2026-11-15' },
      updates_found: [],
      profile_warning:
        env.PREPSTICK_MOCK_WARNING === '1'
          ? 'The stick is read-only or full, so Prep Stick is using a temporary profile. Chats will not be saved.'
          : null,
    };
  }

  function allArticles(): MockArticle[] {
    return [...articles, ...state.documents.map((d) => d.article)];
  }

  function source(articleId: string, passage: number | null) {
    const a = allArticles().find((x) => x.id === articleId)!;
    return {
      article_id: a.id,
      passage,
      title: a.title,
      local_link: `prep://library/${a.id}${passage === null ? '' : `#${passage}`}`,
      source_url: a.source_url,
      license: a.license,
      credit: a.credit,
    };
  }

  function search(q: string, limit: number) {
    const words = q.toLowerCase().split(/\W+/).filter(Boolean);
    const hits: Record<string, unknown>[] = [];
    for (const a of allArticles()) {
      for (const p of a.passages) {
        const hay = (a.title + ' ' + p.text).toLowerCase();
        const score = words.reduce((n, w) => n + (hay.includes(w) ? 1 : 0), 0);
        if (score > 0) {
          hits.push({
            article_id: a.id,
            passage: p.index,
            title: a.title,
            text: p.text.replace(/[*_`#]/g, '').slice(0, 220),
            score,
            origin: a.id.startsWith('doc-') ? 'documents' : 'library',
            pack: a.pack,
            category: a.category ?? 'Other',
          });
        }
      }
    }
    hits.sort((x, y) => (y.score as number) - (x.score as number));
    return hits.slice(0, limit);
  }

  return { state, status, engine, search, source, allArticles, activeModel, libraryOnly, loadMs };
}

export type MockState = ReturnType<typeof createMockState>;

function send(res: ServerResponse, code: number, body?: Json) {
  res.statusCode = code;
  if (body === undefined) return res.end();
  res.setHeader('Content-Type', 'application/json');
  res.end(JSON.stringify(body));
}

function err(res: ServerResponse, code: number, errCode: string, message: string) {
  send(res, code, { error: { code: errCode, message } });
}

async function readJson(req: IncomingMessage): Promise<any> {
  const chunks: Buffer[] = [];
  for await (const c of req) chunks.push(c as Buffer);
  const text = Buffer.concat(chunks).toString('utf8');
  return text ? JSON.parse(text) : {};
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function streamAnswer(m: MockState, req: IncomingMessage, res: ServerResponse, chatId: string, question: string) {
  const msgs = m.state.messages.get(chatId)!;
  const assistant: Msg = {
    id: randomUUID(),
    role: 'assistant',
    content: '',
    sources: [],
    created_at: new Date().toISOString(),
    status: 'complete',
  };
  const userMsg = [...msgs].reverse().find((x) => x.role === 'user')!;
  let closed = false;
  res.on('close', () => {
    if (!res.writableFinished) closed = true;
  });
  res.statusCode = 200;
  res.setHeader('Content-Type', 'text/event-stream');
  res.setHeader('Cache-Control', 'no-cache');
  res.flushHeaders();
  const ev = (name: string, data: unknown) => {
    if (!closed) res.write(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`);
  };
  const save = (status: Msg['status']) => {
    assistant.status = status;
    msgs.push(assistant);
    const chat = m.state.chats.find((c) => c.id === chatId);
    if (chat) chat.updated_at = new Date().toISOString();
  };

  ev('message', { user_message_id: userMsg.id, assistant_message_id: assistant.id });
  const short = question.length > 40 ? question.slice(0, 40) + '...' : question;
  await sleep(400);
  ev('tool', { name: 'search_library', label: `Searching the library for “${short}”` });
  await sleep(900);
  const ans = answerFor(question);
  ev('tool', { name: 'read_article', label: 'Reading an article' });
  await sleep(500);
  if (question.toLowerCase().includes('show')) ev('show_article', { article_id: ans.articleId, passage: ans.passage });
  if (question.toLowerCase().includes('fail')) {
    await sleep(300);
    ev('delta', { text: 'Starting an answer, then ' });
    assistant.content = 'Starting an answer, then ';
    ev('error', { message: 'The engine stopped responding (mock error).' });
    save('error');
    return res.end();
  }
  // Stream in small word chunks.
  const parts = ans.text.match(/\S+\s*|\s+/g) ?? [];
  for (const p of parts) {
    if (closed) break;
    assistant.content += p;
    ev('delta', { text: p });
    await sleep(35);
  }
  if (closed) {
    save('stopped');
    return;
  }
  // Answer self-check. Ask with "revise" for one revision, "unverified" for three failed checks.
  const q = question.toLowerCase();
  const fails = q.includes('unverified') ? 2 : q.includes('revise') ? 1 : 0;
  let attempts = 1;
  for (; ; attempts++) {
    ev('verifying', { attempt: attempts, max: 3 });
    await sleep(1200);
    if (closed) return save('stopped');
    if (attempts > fails || attempts === 3) break;
    ev('retry', { attempt: attempts + 1, max: 3 });
    await sleep(800);
    assistant.content = '';
    for (const p of parts) {
      assistant.content += p;
      ev('delta', { text: p });
      await sleep(20);
    }
  }
  const status = q.includes('unverified') ? 'unverified' : 'verified';
  const highRisk = /can|insulin|flood|generator/.test(q);
  assistant.verification = { status, attempts };
  assistant.high_risk = highRisk;
  ev('verification', { status, attempts, high_risk: highRisk, topics: [], judge_ms: 1200 * attempts, added_ms: 2000 * attempts });
  assistant.sources = [...new Set([ans.passage, 0])].map((p) => m.source(ans.articleId, p));
  ev('sources', { sources: assistant.sources });
  ev('done', { status: 'complete' });
  save('complete');
  res.end();
}

const mockLan: LanStatus = {
  enabled: false,
  url: null,
  address: null,
  port: null,
  addresses: [{ address: '192.168.1.20', interface: 'en0' }],
  pairing: null,
  pairing_ended: null,
  devices: [{ id: 'dev-1', name: 'iPhone', created_at: '2026-11-14T12:00:00Z', last_seen: '2026-11-14T12:30:00Z' }],
};

export function handler(m: MockState) {
  return async (req: IncomingMessage, res: ServerResponse, next: () => void) => {
    const url = new URL(req.url ?? '/', 'http://127.0.0.1');
    const path = url.pathname;
    if (!path.startsWith('/api/')) return next();
    const method = req.method ?? 'GET';
    const parts = path.split('/').filter(Boolean).slice(1); // drop "api"
    try {
      // Status and lifecycle
      if (path === '/api/status' && method === 'GET') return send(res, 200, m.status());
      if (path === '/api/heartbeat' && method === 'POST') {
        m.state.lastHeartbeat = Date.now();
        return send(res, 204);
      }
      if (path === '/api/quit' && method === 'POST') return send(res, 202);

      // Chats
      if (path === '/api/chats' && method === 'GET') {
        const list = [...m.state.chats].sort((a, b) => b.updated_at.localeCompare(a.updated_at));
        return send(res, 200, list);
      }
      if (path === '/api/chats' && method === 'POST') {
        const body = await readJson(req);
        const now = new Date().toISOString();
        const chat = { id: randomUUID(), title: body.title || 'New chat', created_at: now, updated_at: now };
        m.state.chats.push(chat);
        m.state.messages.set(chat.id, []);
        return send(res, 200, chat);
      }
      if (parts[0] === 'chats' && parts[1]) {
        const chat = m.state.chats.find((c) => c.id === parts[1]);
        if (!chat) return err(res, 404, 'not_found', 'No such chat.');
        const msgs = m.state.messages.get(chat.id)!;
        if (parts.length === 2 && method === 'PATCH') {
          const body = await readJson(req);
          chat.title = String(body.title ?? chat.title).slice(0, 120);
          chat.updated_at = new Date().toISOString();
          return send(res, 200, chat);
        }
        if (parts.length === 2 && method === 'DELETE') {
          m.state.chats = m.state.chats.filter((c) => c.id !== chat.id);
          m.state.messages.delete(chat.id);
          return send(res, 204);
        }
        if (parts[2] === 'messages' && method === 'GET') return send(res, 200, msgs);
        if ((parts[2] === 'messages' || parts[2] === 'regenerate') && method === 'POST') {
          if (m.libraryOnly) return err(res, 409, 'no_model', 'This computer cannot run the chat model.');
          if (m.engine().state !== 'ready') return err(res, 409, 'engine_not_ready', 'The model is not ready yet.');
          const body = await readJson(req);
          let question: string;
          if (parts[2] === 'messages') {
            question = String(body.content ?? '');
            msgs.push({ id: randomUUID(), role: 'user', content: question, sources: [], created_at: new Date().toISOString(), status: 'complete' });
            if (chat.title === 'New chat') chat.title = question.slice(0, 60);
          } else {
            if (msgs.at(-1)?.role === 'assistant') msgs.pop();
            const lastUser = [...msgs].reverse().find((x) => x.role === 'user');
            if (!lastUser) return err(res, 400, 'bad_request', 'Nothing to regenerate.');
            question = lastUser.content;
          }
          return streamAnswer(m, req, res, chat.id, question);
        }
      }

      // Phone access: a simple stand-in (off until turned on; one fake code).
      if (path === '/api/lan' || path.startsWith('/api/lan/')) {
        const lan = mockLan;
        if (path === '/api/lan' && method === 'PUT') {
          const body = await readJson(req);
          lan.enabled = !!body.enabled;
          lan.url = lan.enabled ? 'http://192.168.1.20:47474/' : null;
          lan.address = lan.enabled ? '192.168.1.20' : null;
          lan.port = lan.enabled ? 47474 : null;
          if (!lan.enabled) lan.pairing = null;
        } else if (path === '/api/lan/pairing' && method === 'POST') {
          lan.pairing = {
            code: '123456',
            url: 'http://192.168.1.20:47474/#/pair?code=123456',
            expires_at: new Date(Date.now() + 5 * 60_000).toISOString(),
            tries_left: 5,
            qr_svg: null,
          };
        } else if (path === '/api/lan/pairing' && method === 'DELETE') {
          lan.pairing = null;
          lan.pairing_ended = 'cancelled';
        } else if (parts[1] === 'devices' && method === 'DELETE') {
          lan.devices = lan.devices.filter((d) => d.id !== parts[2]);
          return send(res, 204);
        }
        return send(res, 200, lan);
      }

      // Settings and models
      if (path === '/api/settings' && method === 'GET') return send(res, 200, m.state.settings);
      if (path === '/api/settings' && method === 'PUT') {
        const body = await readJson(req);
        m.state.settings = { ...m.state.settings, ...body };
        return send(res, 200, m.state.settings);
      }
      if (path === '/api/models/switch' && method === 'POST') {
        const body = await readJson(req);
        const model = models.find((x) => x.id === body.model_id);
        if (!model || m.libraryOnly) return err(res, 400, 'bad_request', 'That model cannot run on this computer.');
        m.state.modelId = model.id;
        m.state.settings.model_id = model.id;
        m.state.loadStart = Date.now();
        return send(res, 202);
      }

      // Library
      if (path === '/api/library/search' && method === 'GET') {
        const q = url.searchParams.get('q') ?? '';
        const limit = Math.min(50, Number(url.searchParams.get('limit') ?? 20) || 20);
        return send(res, 200, m.search(q, limit));
      }
      if (path === '/api/library/packs' && method === 'GET') return send(res, 200, packs);
      const browsed = method === 'GET' ? browseRoute(url, m.allArticles(), packs) : null;
      if (browsed) return send(res, browsed.status, browsed.body as Json);
      if (parts[0] === 'library' && parts[1] === 'articles' && parts[2] && method === 'GET') {
        const wanted = decodeURIComponent(parts[2]);
        const a = m.allArticles().find((x) => x.id === wanted) ?? generatedArticle(wanted);
        if (!a) return err(res, 404, 'not_found', 'No such article.');
        const origin = a.id.startsWith('doc-') ? 'documents' : 'library';
        return send(res, 200, { ...a, category: a.category ?? 'Other', origin });
      }

      // Documents
      if (path === '/api/documents' && method === 'GET') return send(res, 200, m.state.documents.map((d) => d.info));
      if (path === '/api/documents' && method === 'POST') {
        const request = new Request('http://127.0.0.1' + path, {
          method: 'POST',
          headers: req.headers as Record<string, string>,
          body: Readable.toWeb(req) as ReadableStream,
          duplex: 'half',
        } as RequestInit);
        const form = await request.formData();
        const file = form.get('file');
        if (!(file instanceof File)) return err(res, 400, 'bad_request', 'No file in the upload.');
        if (file.size > 50 * 1024 * 1024) return err(res, 413, 'too_large', 'Files can be up to 50 MB.');
        if (!/\.(pdf|txt|md)$/i.test(file.name)) return err(res, 400, 'unsupported', 'Only PDF, .txt, and .md files.');
        const id = 'doc-' + randomUUID().slice(0, 8);
        const text = /\.pdf$/i.test(file.name) ? '(PDF text would be extracted here by the server.)' : await file.text();
        const chunks = text.match(/[\s\S]{1,1500}/g) ?? [''];
        const info = { id, file_name: file.name, size_bytes: file.size, passage_count: chunks.length, added_at: new Date().toISOString() };
        m.state.documents.push({
          info,
          article: { id, title: file.name, pack: null, source_url: null, license: null, credit: null, passages: chunks.map((t, index) => ({ index, text: t })) },
        });
        return send(res, 200, info);
      }
      if (parts[0] === 'documents' && parts[1] && method === 'DELETE') {
        const before = m.state.documents.length;
        m.state.documents = m.state.documents.filter((d) => d.info.id !== parts[1]);
        if (m.state.documents.length === before) return err(res, 404, 'not_found', 'No such document.');
        return send(res, 204);
      }

      // About
      if (path === '/api/about' && method === 'GET') {
        return send(res, 200, { licenses: softwareLicenses, library_licenses_md: licensesMd });
      }

      return err(res, 404, 'not_found', `Mock has no ${method} ${path}`);
    } catch (e) {
      if (!res.headersSent) return err(res, 500, 'internal', String(e));
      res.end();
    }
  };
}

export function mockApi(): Plugin {
  return {
    name: 'prepstick-mock-api',
    configureServer(server) {
      const m = createMockState();
      server.middlewares.use(handler(m));
      const mode = m.libraryOnly ? 'library-only' : 'chat';
      server.config.logger.info(`  Prep Stick mock API on /api (${mode} mode)`);
    },
  };
}
