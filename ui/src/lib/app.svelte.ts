// App-wide state: server status, settings, chats, route, lifecycle.

import { api } from './api';
import { parseHash, type Route } from './links';
import type { Chat, Settings, Status, Theme } from './types';

const FAST_POLL_MS = 1000;
const SLOW_POLL_MS = 10_000;
const HEARTBEAT_MS = 5000;

class AppState {
  status = $state<Status | null>(null);
  /** Consecutive failed status polls. */
  statusFailures = $state(0);
  settings = $state<Settings | null>(null);
  chats = $state<Chat[]>([]);
  chatsLoaded = $state(false);
  route = $state<Route>(parseHash(location.hash));
  stopped = $state(false);
  sidebarOpen = $state(false);
  profileWarningDismissed = $state(false);
  /** Article shown beside the chat (from `show_article` events). */
  panel = $state<{ articleId: string; passage: number | null } | null>(null);

  private pollTimer: ReturnType<typeof setTimeout> | undefined;
  private heartbeatTimer: ReturnType<typeof setInterval> | undefined;

  /** False on library-only hosts: no chat model at all. */
  get chatAvailable(): boolean {
    const s = this.status;
    if (!s) return true;
    return s.host_tier !== 'library_only' && s.engine.state !== 'no_model';
  }

  get engineReady(): boolean {
    return this.status?.engine.state === 'ready';
  }

  get engineBusy(): boolean {
    const st = this.status?.engine.state;
    return st === 'loading' || st === 'not_started';
  }

  /** The server is not answering after it did before. */
  get connectionLost(): boolean {
    return this.status !== null && this.statusFailures >= 3;
  }

  start() {
    window.addEventListener('hashchange', () => {
      this.route = parseHash(location.hash);
      this.sidebarOpen = false;
    });
    this.poll();
    void this.loadSettings();
    void this.refreshChats();
    this.heartbeatTimer = setInterval(() => {
      if (!this.stopped) api.heartbeat().catch(() => {});
    }, HEARTBEAT_MS);
    api.heartbeat().catch(() => {});
    // Keep the tab alive between heartbeats when it comes back into view.
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible' && !this.stopped) {
        api.heartbeat().catch(() => {});
        this.pollNow();
      }
    });
  }

  private async poll() {
    if (this.stopped) return;
    try {
      this.status = await api.status();
      this.statusFailures = 0;
    } catch {
      this.statusFailures += 1;
    }
    const st = this.status?.engine.state;
    const fast = !this.status || st === 'loading' || st === 'not_started';
    this.pollTimer = setTimeout(() => this.poll(), fast ? FAST_POLL_MS : SLOW_POLL_MS);
  }

  /** Poll right away (after a model switch, for example). */
  pollNow() {
    clearTimeout(this.pollTimer);
    void this.poll();
  }

  async loadSettings() {
    try {
      this.settings = await api.getSettings();
      applyTheme(this.settings.theme);
    } catch {
      // Status poll shows connection problems.
    }
  }

  async saveSettings(patch: Partial<Settings>) {
    const next = { ...(this.settings ?? { model_id: null, cache_model_locally: false, theme: 'system' as Theme }), ...patch };
    this.settings = next;
    applyTheme(next.theme);
    this.settings = await api.putSettings(next);
  }

  async switchModel(modelId: string) {
    await api.switchModel(modelId);
    // Show loading right away; the next status poll fills in progress.
    if (this.status) {
      this.status = {
        ...this.status,
        engine: { state: 'loading', model_id: modelId, progress: null, message: 'Loading the model' },
      };
    }
    if (this.settings) this.settings = { ...this.settings, model_id: modelId };
    this.pollNow();
  }

  async refreshChats() {
    try {
      this.chats = await api.listChats();
      this.chatsLoaded = true;
    } catch {
      // Library-only hosts or a not-ready server can fail here; leave the list as is.
    }
  }

  async quit() {
    try {
      await api.quit();
    } catch {
      // The server may already be gone; show the stopped screen either way.
    }
    this.stopped = true;
    clearTimeout(this.pollTimer);
    clearInterval(this.heartbeatTimer);
  }
}

export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === 'system') delete root.dataset.theme;
  else root.dataset.theme = theme;
}

export function navigate(hash: string) {
  if (location.hash === hash) return;
  location.hash = hash;
}

export const app = new AppState();
