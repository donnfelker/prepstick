// Per-chat message state and streaming. Sessions outlive the view, so a reply keeps
// streaming if the user opens the library mid-answer.

import { api, ApiError, isAbort } from './api';
import { app } from './app.svelte';
import { applyCheckEvent, type CheckStage } from './answer';
import { mergePlaces } from './directions';
import { restartHint } from './restart';
import type { Message, MessageStatus, Source } from './types';

export interface UiMessage extends Message {
  streaming?: boolean;
  toolLabel?: string | null;
  errorMessage?: string | null;
  /** Self-check stage while it runs (see `checkStageText`). */
  check?: CheckStage | null;
  /** A revision is coming: the shown text is the old attempt, faded. */
  replacing?: boolean;
  /** Photos just sent, as data URLs, shown until the stored copies load. */
  localImages?: string[];
}

let tempId = 0;
const temp = (p: string) => `${p}-local-${++tempId}`;

export class ChatSession {
  messages = $state<UiMessage[]>([]);
  loaded = $state(false);
  loadError = $state<string | null>(null);
  streaming = $state(false);
  private controller: AbortController | null = null;

  constructor(public id: string) {}

  async load() {
    try {
      this.messages = await api.messages(this.id);
      this.loadError = null;
    } catch (e) {
      this.loadError = e instanceof Error ? e.message : String(e);
    } finally {
      this.loaded = true;
    }
  }

  async send(content: string, photos: string[] = []) {
    if (this.streaming) return;
    const now = new Date().toISOString();
    this.messages.push({
      id: temp('u'),
      role: 'user',
      content,
      sources: [],
      created_at: now,
      status: 'complete',
      localImages: photos.length ? photos : undefined,
    });
    await this.run((signal) => api.send(this.id, content, signal, photos));
  }

  async regenerate() {
    if (this.streaming) return;
    const last = this.messages.at(-1);
    if (last?.role === 'assistant') this.messages.pop();
    await this.run((signal) => api.regenerate(this.id, signal));
  }

  stop() {
    this.controller?.abort();
  }

  private async run(start: (signal: AbortSignal) => ReturnType<typeof api.send>) {
    this.controller = new AbortController();
    this.streaming = true;
    this.messages.push({
      id: temp('a'),
      role: 'assistant',
      content: '',
      sources: [],
      created_at: new Date().toISOString(),
      status: 'complete',
      streaming: true,
      toolLabel: null,
    });
    // Work through the proxied array element so updates are reactive.
    const idx = this.messages.length - 1;
    const msg = () => this.messages[idx];
    const userIdx = idx - 1;
    let finalStatus: MessageStatus | null = null;
    try {
      for await (const ev of start(this.controller.signal)) {
        const m = msg();
        switch (ev.event) {
          case 'message':
            m.id = ev.data.assistant_message_id;
            if (this.messages[userIdx]?.role === 'user') this.messages[userIdx].id = ev.data.user_message_id;
            break;
          case 'tool':
            m.toolLabel = ev.data.label;
            break;
          case 'show_article':
            app.panel = { articleId: ev.data.article_id, passage: ev.data.passage ?? null };
            break;
          case 'show_place':
            m.places = mergePlaces([...(m.places ?? []), ev.data]);
            break;
          case 'delta':
          case 'verifying':
          case 'retry':
          case 'verification':
            applyCheckEvent(m, ev);
            break;
          case 'sources':
            m.sources = ev.data.sources as Source[];
            break;
          case 'done':
            finalStatus = ev.data.status ?? 'complete';
            break;
          case 'error':
            finalStatus = 'error';
            m.errorMessage = ev.data.message;
            break;
        }
      }
      if (!finalStatus) {
        // Stream closed without done/error.
        finalStatus = 'error';
        msg().errorMessage = 'The answer was cut off.';
      }
    } catch (e) {
      if (isAbort(e)) {
        finalStatus = 'stopped';
      } else {
        finalStatus = 'error';
        msg().errorMessage = describeError(e);
      }
    } finally {
      const m = msg();
      m.status = finalStatus ?? 'error';
      m.streaming = false;
      m.toolLabel = null;
      m.check = null;
      m.replacing = false;
      this.streaming = false;
      this.controller = null;
      void app.refreshChats();
    }
  }
}

function describeError(e: unknown): string {
  if (e instanceof ApiError) {
    if (e.code === 'engine_not_ready') return 'The model is still loading. Try again in a moment.';
    if (e.code === 'no_vision') return 'The model cannot read photos right now. You can still ask in words.';
    if (e.code === 'no_model') {
      return app.status?.host_tier === 'library_only'
        ? 'This computer does not have enough memory for the chat model. You can still browse and search the library.'
        : 'This stick has no chat model. You can still browse and search the library.';
    }
    return e.message;
  }
  if (e instanceof TypeError) {
    return `Lost contact with Prep Stick. It may have stopped, or the stick was removed. ${restartHint(app.status?.host?.os, { phone: app.isPhone, userAgent: navigator.userAgent })}`;
  }
  return e instanceof Error ? e.message : String(e);
}

const sessions = new Map<string, ChatSession>();

export function session(id: string): ChatSession {
  let s = sessions.get(id);
  if (!s) {
    s = new ChatSession(id);
    sessions.set(id, s);
    void s.load();
  }
  return s;
}

export function dropSession(id: string) {
  sessions.get(id)?.stop();
  sessions.delete(id);
}

/** Text and photos waiting to be sent once a new chat exists (home screen → new chat). */
export const pending = { text: null as string | null, photos: [] as string[] };
