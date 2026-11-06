// Types from docs/api.md and the Rust structs in crates/common and crates/library.

export type Tier = 'library_only' | 'standard' | 'large';
export type Theme = 'system' | 'light' | 'dark';
export type EngineBackend = 'metal' | 'vulkan' | 'cuda' | 'cpu-avx2' | 'cpu-baseline';

export type EngineState =
  | { state: 'not_started' }
  | { state: 'no_model' }
  | { state: 'loading'; model_id: string; progress: number | null; message: string }
  | { state: 'ready'; model_id: string; backend: EngineBackend; base_url?: string }
  | { state: 'failed'; message: string };

export interface HostInfo {
  os: string;
  arch: string;
  os_version: string | null;
  cpu_brand: string;
  cpu_features: { avx2: boolean; neon: boolean };
  total_ram_bytes: number;
  unified_memory: boolean;
  gpus: { name: string; vendor: string; vram_bytes: number | null }[];
}

export interface ModelEntry {
  id: string;
  display_name: string;
  file: string;
  tier: Tier;
  sha256: string;
  size_bytes: number;
  license: string;
  context_length: number;
  small_model_notice: boolean;
}

export interface PackInfo {
  id: string;
  name: string;
  date: string;
  article_count: number;
}

export interface Status {
  product: string;
  version: string;
  offline: boolean;
  engine: EngineState;
  host: HostInfo;
  host_tier: Tier;
  active_model: ModelEntry | null;
  models: ModelEntry[];
  library: { packs: PackInfo[]; available?: boolean; error?: string | null };
  profile_warning: string | null;
}

export interface Chat {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
}

export interface Source {
  article_id: string;
  passage: number | null;
  title: string;
  local_link: string;
  source_url: string | null;
  license: string | null;
  credit: string | null;
}

export type MessageStatus = 'complete' | 'stopped' | 'error';

export interface Message {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  sources: Source[];
  created_at: string;
  status: MessageStatus;
}

export interface Settings {
  model_id: string | null;
  cache_model_locally: boolean;
  theme: Theme;
}

export interface SearchHit {
  article_id: string;
  passage: number;
  title: string;
  text: string;
  score: number;
  origin: 'library' | 'documents' | string;
  pack: string | null;
}

export interface Passage {
  index: number;
  text: string;
}

export interface Article {
  id: string;
  title: string;
  pack: string | null;
  source_url: string | null;
  license: string | null;
  credit: string | null;
  passages: Passage[];
}

export interface DocumentInfo {
  id: string;
  file_name: string;
  size_bytes: number;
  passage_count: number;
  added_at: string;
}

export interface About {
  licenses: { name: string; license: string; text: string }[];
  library_licenses_md: string;
}

/** Events on the send/regenerate SSE stream. */
export type StreamEvent =
  | { event: 'message'; data: { user_message_id: string; assistant_message_id: string } }
  | { event: 'tool'; data: { name: string; label: string } }
  | { event: 'show_article'; data: { article_id: string; passage: number | null } }
  | { event: 'delta'; data: { text: string } }
  | { event: 'sources'; data: { sources: Source[] } }
  | { event: 'done'; data: { status: MessageStatus } }
  | { event: 'error'; data: { message: string } };
