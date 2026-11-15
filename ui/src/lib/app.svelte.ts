// App-wide state: server status, settings, chats, route, lifecycle.

import { ApiError, api, setLockedHandler } from './api';
import { parseHash, type Route } from './links';
import type { Chat, Settings, Status, Theme } from './types';

const FAST_POLL_MS = 1000;
const SLOW_POLL_MS = 10_000;
const HEARTBEAT_MS = 5000;
/** While locked, look for an unlock on the computer this often (phones mostly). */
const LOCKED_POLL_MS = 3000;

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
  /** A phone on the Wi-Fi that is not paired (or was removed): show the pairing screen. */
  pairRequired = $state(false);
  /** Article shown beside the chat (from `show_article` events). */
  panel = $state<{ articleId: string; passage: number | null } | null>(null);

  private pollTimer: ReturnType<typeof setTimeout> | undefined;
  private heartbeatTimer: ReturnType<typeof setInterval> | undefined;

  /** A passphrase is set and Prep Stick is locked: show the lock screen. */
  get locked(): boolean {
    return this.status?.lock?.locked === true;
  }

  get lockEnabled(): boolean {
    return this.status?.lock?.enabled === true;
  }

  /** The server said `423 locked` (auto-lock): show the lock screen now. */
  markLocked() {
    if (this.status && !this.locked) {
      this.status = { ...this.status, lock: { enabled: true, locked: true } };
      this.chats = [];
      this.panel = null;
    }
    this.pollNow();
  }

  /** After an unlock on this page. */
  async unlocked() {
    if (this.status) this.status = { ...this.status, lock: { enabled: true, locked: false } };
    this.pollNow();
    await this.refreshChats();
  }

  async lockNow() {
    try {
      await api.lockNow();
    } finally {
      this.markLocked();
    }
  }

  /** False on library-only hosts: no chat model at all. */
  get chatAvailable(): boolean {
    const s = this.status;
    if (!s) return true;
    return s.host_tier !== 'library_only' && s.engine.state !== 'no_model';
  }

  get engineReady(): boolean {
    return this.status?.engine.state === 'ready';
  }

  /** The running model can read photos. */
  get vision(): boolean {
    const e = this.status?.engine;
    return e?.state === 'ready' && e.vision === true;
  }

  /** This stick and computer have the speech engine: show the microphone. */
  get voice(): boolean {
    return this.status?.speech?.available === true;
  }

  get engineBusy(): boolean {
    const st = this.status?.engine.state;
    return st === 'loading' || st === 'not_started';
  }

  /** This page is a paired phone on the Wi-Fi, not the computer running Prep Stick. */
  get isPhone(): boolean {
    return this.status?.lan?.client === 'phone';
  }

  /** The server is not answering after it did before. */
  get connectionLost(): boolean {
    return this.status !== null && this.statusFailures >= 3;
  }

  start() {
    setLockedHandler(() => this.markLocked());
    window.addEventListener('hashchange', () => {
      this.route = parseHash(location.hash);
      this.sidebarOpen = false;
    });
    this.poll();
    void this.loadSettings();
    void this.refreshChats();
    this.heartbeatTimer = setInterval(() => this.beat(), HEARTBEAT_MS);
    this.beat();
    // Tell the server at once when the tab is hidden (it then waits much longer, since
    // background timers slow down) and when it is shown again.
    document.addEventListener('visibilitychange', () => {
      if (this.stopped) return;
      this.beat();
      if (document.visibilityState === 'visible') this.pollNow();
    });
    // Closing the tab: back to the short timeout, so the app quits soon after.
    window.addEventListener('pagehide', () => {
      if (!this.stopped) void api.heartbeatClosing();
    });
  }

  private beat() {
    if (this.stopped || this.pairRequired) return;
    const visibility = document.visibilityState === 'hidden' ? 'hidden' : 'visible';
    api.heartbeat(visibility).catch(() => {});
  }

  private async poll() {
    if (this.stopped) return;
    try {
      const wasLocked = this.locked;
      this.status = await api.status();
      this.statusFailures = 0;
      // Unlocked on the computer (seen from a phone, or another tab).
      if (wasLocked && !this.locked) void this.refreshChats();
      if (!wasLocked && this.locked) {
        this.chats = [];
        this.panel = null;
      }
    } catch (e) {
      if (e instanceof ApiError && e.code === 'pair_required') {
        // Not paired, or removed on the computer. The pairing screen reloads the page.
        this.pairRequired = true;
        this.status = null;
        return;
      }
      this.statusFailures += 1;
    }
    const st = this.status?.engine.state;
    // After a miss, check again soon so a stopped app shows within a few seconds.
    const fast = !this.status || this.statusFailures > 0 || st === 'loading' || st === 'not_started';
    const wait = fast ? FAST_POLL_MS : this.locked ? LOCKED_POLL_MS : SLOW_POLL_MS;
    this.pollTimer = setTimeout(() => this.poll(), wait);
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
    const next = { ...(this.settings ?? { model_id: null, cache_model_locally: false, theme: 'dark' as Theme }), ...patch };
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
  // No attribute (before settings load) is night, the Field Kit default.
  root.dataset.theme = theme;
}

export function navigate(hash: string) {
  if (location.hash === hash) return;
  location.hash = hash;
}

export const app = new AppState();
