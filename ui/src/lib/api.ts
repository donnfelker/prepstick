// The one module that talks to the Prep Stick server. Contract: docs/api.md.

import { readSse } from './sse';
import type {
  About,
  Article,
  BrowseIndex,
  BrowsePage,
  LetterCounts,
  Chat,
  DocumentInfo,
  LanStatus,
  LockStatus,
  Message,
  Note,
  NoteInfo,
  PairedDevice,
  PackInfo,
  SearchHit,
  Settings,
  Status,
  StreamEvent,
  Transcript,
} from './types';

export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

/** Called when the server answers `423 locked` (auto-lock, or locked on the computer). */
let onLocked: () => void = () => {};
export function setLockedHandler(f: () => void) {
  onLocked = f;
}

async function request<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const init: RequestInit = { method, credentials: 'same-origin', signal, headers: {} };
  if (body instanceof FormData) {
    init.body = body;
  } else if (body !== undefined) {
    init.body = JSON.stringify(body);
    (init.headers as Record<string, string>)['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, init);
  if (!res.ok) throw await toError(res);
  if (res.status === 202 || res.status === 204) return undefined as T;
  const text = await res.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

async function toError(res: Response): Promise<ApiError> {
  let code = 'http_' + res.status;
  let message = res.statusText || 'Request failed';
  try {
    const j = await res.json();
    if (j?.error) {
      code = j.error.code ?? code;
      message = j.error.message ?? message;
    }
  } catch {
    // not JSON
  }
  if (code === 'library_unavailable') message = 'The library on the stick could not be opened. Chat still works, but without citations.';
  // Document upload wording, unless the server's message is about photos or recordings.
  if (code === 'too_large' && !/photo|record/i.test(message)) message = 'That file is over the 50 MB limit.';
  if (code === 'unsupported_type' && !/photo|record/i.test(message)) message = 'Only PDF, .txt, and .md files can be added.';
  if (code === 'locked') onLocked();
  if (res.status === 401 && code === 'pair_required') message = 'This phone is not paired. Pair it again from Settings on the computer.';
  else if (res.status === 401) message = 'This tab lost its session. Open Prep Stick again from its launcher.';
  return new ApiError(res.status, code, message);
}

const enc = encodeURIComponent;

/** Filters for the browse list. Empty fields are left out of the request. */
export interface BrowseFilter {
  pack?: string;
  category?: string;
  letter?: string;
  title?: string;
}

function browseParams(f: BrowseFilter, extra: Record<string, number> = {}): string {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(f)) if (v) p.set(k, v);
  for (const [k, v] of Object.entries(extra)) p.set(k, String(v));
  return p.toString();
}

export const api = {
  status: () => request<Status>('GET', '/api/status'),
  /** `visibility` is `document.visibilityState`; the server waits much longer for the
   * next heartbeat from a hidden tab, since browsers slow its timers. */
  heartbeat: (visibility: 'visible' | 'hidden') => request<void>('POST', '/api/heartbeat', { visibility }),
  /** Last heartbeat from `pagehide`: `keepalive` lets it finish as the tab closes. */
  heartbeatClosing: () =>
    fetch('/api/heartbeat', {
      method: 'POST',
      credentials: 'same-origin',
      keepalive: true,
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ visibility: 'closing' }),
    }).catch(() => {}),
  quit: () => request<void>('POST', '/api/quit'),

  listChats: () => request<Chat[]>('GET', '/api/chats'),
  createChat: (title?: string) => request<Chat>('POST', '/api/chats', title ? { title } : {}),
  renameChat: (id: string, title: string) => request<Chat>('PATCH', `/api/chats/${enc(id)}`, { title }),
  deleteChat: (id: string) => request<void>('DELETE', `/api/chats/${enc(id)}`),
  messages: (id: string) => request<Message[]>('GET', `/api/chats/${enc(id)}/messages`),

  notes: (q = '', signal?: AbortSignal) =>
    request<NoteInfo[]>('GET', q.trim() ? `/api/notes?q=${enc(q.trim())}` : '/api/notes', undefined, signal),
  note: (id: string) => request<Note>('GET', `/api/notes/${enc(id)}`),
  createNote: (title?: string, body?: string) => request<Note>('POST', '/api/notes', { title, body }),
  updateNote: (id: string, patch: { title?: string; body?: string }) =>
    request<Note>('PATCH', `/api/notes/${enc(id)}`, patch),
  deleteNote: (id: string) => request<void>('DELETE', `/api/notes/${enc(id)}`),

  getSettings: () => request<Settings>('GET', '/api/settings'),
  putSettings: (s: Settings) => request<Settings>('PUT', '/api/settings', s),
  switchModel: (model_id: string) => request<void>('POST', '/api/models/switch', { model_id }),

  search: (q: string, limit = 20, signal?: AbortSignal) =>
    request<SearchHit[]>('GET', `/api/library/search?q=${enc(q)}&limit=${limit}`, undefined, signal),
  article: (id: string) => request<Article>('GET', `/api/library/articles/${enc(id)}`),
  packs: () => request<PackInfo[]>('GET', '/api/library/packs'),
  browse: () => request<BrowseIndex>('GET', '/api/library/browse'),
  browseArticles: (f: BrowseFilter, offset = 0, limit = 100, signal?: AbortSignal) =>
    request<BrowsePage>('GET', `/api/library/browse/articles?${browseParams(f, { offset, limit })}`, undefined, signal),
  browseLetters: (f: Pick<BrowseFilter, 'pack' | 'category'>, signal?: AbortSignal) =>
    request<LetterCounts>('GET', `/api/library/browse/letters?${browseParams(f)}`, undefined, signal),

  documents: () => request<DocumentInfo[]>('GET', '/api/documents'),
  uploadDocument: (file: File) => {
    const fd = new FormData();
    fd.append('file', file, file.name);
    return request<DocumentInfo>('POST', '/api/documents', fd);
  },
  deleteDocument: (id: string) => request<void>('DELETE', `/api/documents/${enc(id)}`),

  /** Voice input: the recording to text, for the composer (docs/api.md "Voice input"). */
  transcribe: (audio: Blob, name: string) => {
    const fd = new FormData();
    fd.append('audio', audio, name);
    return request<Transcript>('POST', '/api/transcribe', fd);
  },

  about: () => request<About>('GET', '/api/about'),

  // Passphrase lock (docs/api.md "Passphrase lock"). Computer only.
  lock: () => request<LockStatus>('GET', '/api/lock'),
  lockSetup: (passphrase: string, auto_lock_minutes: number) =>
    request<LockStatus>('POST', '/api/lock/setup', { passphrase, auto_lock_minutes }),
  unlock: (passphrase: string) => request<LockStatus>('POST', '/api/lock/unlock', { passphrase }),
  lockNow: () => request<LockStatus>('POST', '/api/lock/lock'),
  lockChange: (passphrase: string, new_passphrase: string) =>
    request<LockStatus>('POST', '/api/lock/change', { passphrase, new_passphrase }),
  lockRemove: (passphrase: string) => request<LockStatus>('POST', '/api/lock/remove', { passphrase }),
  lockSettings: (auto_lock_minutes: number) =>
    request<LockStatus>('PUT', '/api/lock/settings', { auto_lock_minutes }),

  // Phone access (docs/api.md "Phone access"). The first five are computer only.
  lan: () => request<LanStatus>('GET', '/api/lan'),
  setLan: (enabled: boolean, address?: string) =>
    request<LanStatus>('PUT', '/api/lan', address ? { enabled, address } : { enabled }),
  newPairingCode: () => request<LanStatus>('POST', '/api/lan/pairing'),
  cancelPairingCode: () => request<LanStatus>('DELETE', '/api/lan/pairing'),
  removeDevice: (id: string) => request<void>('DELETE', `/api/lan/devices/${enc(id)}`),
  /** On a phone: trade the code for a device cookie. */
  pair: (code: string, name?: string) =>
    request<{ device: PairedDevice }>('POST', '/api/pair', name ? { code, name } : { code }),

  /** Send a message (with optional photos as JPEG data URLs) and stream the reply. Abort `signal` to stop. */
  send: (chatId: string, content: string, signal: AbortSignal, photos: string[] = []) =>
    stream(
      `/api/chats/${enc(chatId)}/messages`,
      photos.length ? { content, images: photos.map((data) => ({ data })) } : { content },
      signal,
    ),
  regenerate: (chatId: string, signal: AbortSignal) => stream(`/api/chats/${enc(chatId)}/regenerate`, {}, signal),
};

const KNOWN = new Set([
  'message',
  'tool',
  'show_article',
  'show_place',
  'delta',
  'verifying',
  'retry',
  'verification',
  'sources',
  'done',
  'error',
]);

async function* stream(path: string, body: unknown, signal: AbortSignal): AsyncGenerator<StreamEvent> {
  const res = await fetch(path, {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json', Accept: 'text/event-stream' },
    body: JSON.stringify(body),
    signal,
  });
  if (!res.ok) throw await toError(res);
  if (!res.body) throw new ApiError(0, 'no_body', 'The server sent an empty reply.');
  for await (const raw of readSse(res.body)) {
    if (!KNOWN.has(raw.event)) continue;
    let data: unknown;
    try {
      data = JSON.parse(raw.data);
    } catch {
      continue;
    }
    yield { event: raw.event, data } as StreamEvent;
  }
}

export function isAbort(e: unknown): boolean {
  return e instanceof DOMException && e.name === 'AbortError';
}
