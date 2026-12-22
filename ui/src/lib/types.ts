// Types from docs/api.md and the Rust structs in crates/common and crates/library.

export type Tier = 'library_only' | 'standard' | 'large';
export type Theme = 'system' | 'light' | 'dark';
export type EngineBackend = 'metal' | 'vulkan' | 'cuda' | 'cpu-avx2' | 'cpu-baseline';

export type EngineState =
  | { state: 'not_started' }
  | { state: 'no_model' }
  | { state: 'loading'; model_id: string; progress: number | null; message: string }
  | { state: 'ready'; model_id: string; backend: EngineBackend; base_url?: string; vision?: boolean }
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
  /** Product name, e.g. "Scout". */
  display_name: string;
  /** The real model, e.g. "Qwen3.5 4B". Missing on sticks made before the product names. */
  base_model?: string;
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
  /** This stick's version and build date (`VERSION`). Older servers omit it. */
  stick?: { version: string; built: string | null };
  /** Update files the launcher found at start. Older servers omit it. */
  updates_found?: UpdateFound[];
  maps?: { available: boolean; regions: { id: string; name: string; layers: string[]; places: boolean; size_bytes: number }[]; error: string | null };
  /** Phone access. Older servers omit it. */
  lan?: LanBrief;
  /** Passphrase lock. Older servers omit it. */
  lock?: { enabled: boolean; locked: boolean };
  /** Voice input: the speech engine starts on first use. Older servers omit it. */
  speech?: {
    available: boolean;
    engine?: { state: 'stopped' | 'starting' | 'ready' } | { state: 'failed'; message: string };
  };
}

/** `status.updates_found[]`: one `*.prepstick-update` file found at start. */
export interface UpdateFound {
  file: string;
  location: 'stick' | 'stick_updates' | 'downloads';
  version: string | null;
  released: string | null;
  kind: 'full' | 'addon' | 'unknown' | null;
  action: string;
  message: string | null;
}

/** `POST /api/transcribe`. */
export interface Transcript {
  text: string;
  seconds: number;
}

/** `GET /api/lock` and the lock routes (computer only). */
export interface LockStatus {
  enabled: boolean;
  locked: boolean;
  /** `null` when no passphrase is set. 0 means never. */
  auto_lock_minutes: number | null;
  auto_lock_choices: number[];
  min_passphrase_chars: number;
}

/** `status.lan`: is phone access on, and is this page the computer or a phone. */
export interface LanBrief {
  enabled: boolean;
  /** The LAN URL; only sent to the computer. */
  url?: string | null;
  client: 'computer' | 'phone';
  device: PairedDevice | null;
}

export interface PairedDevice {
  id: string;
  name: string;
  created_at: string;
  last_seen: string;
}

/** `GET /api/lan` (computer only). */
export interface LanStatus {
  enabled: boolean;
  url: string | null;
  address: string | null;
  port: number | null;
  addresses: { address: string; interface: string }[];
  pairing: { code: string; url: string; expires_at: string; tries_left: number; qr_svg: string | null } | null;
  pairing_ended: 'paired' | 'too_many_tries' | 'expired' | 'cancelled' | null;
  devices: PairedDevice[];
}

export interface Chat {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
}

/** `GET /api/notes` (no text). */
export interface NoteInfo {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
}

export interface Note extends NoteInfo {
  body: string;
}

export interface Source {
  article_id: string;
  passage: number | null;
  title: string;
  local_link: string;
  source_url: string | null;
  license: string | null;
  credit: string | null;
  /** `/library/original/<id>?p=<passage>` when the article's source PDF is on the stick. */
  original_url?: string | null;
  /** From a book published before 1931 (the self-reliance pack); sent only when true. */
  historical?: boolean;
}

export type MessageStatus = 'complete' | 'stopped' | 'error';

export interface Message {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  sources: Source[];
  /** Places the answer found on the offline map (find_place). Older servers omit it. */
  places?: ShowPlace[];
  created_at: string;
  status: MessageStatus;
  /** Answer self-check result. Null for user messages, unfinished answers, and older answers. */
  verification?: Verification | null;
  /** The question or answer matched a danger-list topic. Older servers omit it. */
  high_risk?: boolean;
  /** Photos on a user message. Older servers omit it. */
  images?: ImageRef[];
  /** An answer about a photo of a living thing, water, or an injury: show the photo notice. */
  photo_notice?: boolean;
}

/** A stored chat photo (`GET /api/chats/{id}/images/{image_id}`). */
export interface ImageRef {
  id: string;
  width: number;
  height: number;
}

/** `guarded`: the topic guard answered with library quotes, no model answer (attempts 0). */
export type VerificationStatus = 'verified' | 'unverified' | 'off' | 'guarded';

export interface Verification {
  status: VerificationStatus;
  /** Answers written in the turn, 1 to 3; 0 when `guarded`. */
  attempts: number;
}

/** Data of the `verification` stream event. */
export interface VerificationEvent extends Verification {
  high_risk: boolean;
  /** Older servers omit it. */
  photo_notice?: boolean;
  topics: string[];
  judge_ms: number;
  added_ms: number;
}

export interface Settings {
  model_id: string | null;
  cache_model_locally: boolean;
  theme: Theme;
  /** Answer self-check (judge loop). On by default; older servers omit it. */
  self_check?: boolean;
  /** Hybrid search (keywords plus meaning). No UI control; older servers omit it. */
  hybrid_search?: boolean;
  /** The chat's first-run card about cited answers was dismissed. Older servers omit it. */
  citations_card_seen?: boolean;
}

export interface SearchHit {
  article_id: string;
  passage: number;
  title: string;
  text: string;
  score: number;
  origin: 'library' | 'documents' | string;
  pack: string | null;
  /** Browse category of the hit's article. */
  category?: string | null;
}

export interface Passage {
  index: number;
  text: string;
  /** PDF page (1-based) of the article's original where this passage starts. */
  page?: number | null;
  /** Pictures from the original web page, each before paragraph `at` of `text`. */
  images?: PassageImage[];
}

export interface PassageImage {
  /** `images/<file>`, relative to the pack folder. */
  path: string;
  /** Empty for a decorative picture. */
  alt: string;
  at: number;
}

/** The source file kept in the article's pack. */
export interface ArticleOriginal {
  pack: string;
  /** `originals/<file>.pdf`. */
  path: string;
  kind: 'pdf' | string;
}

export interface Article {
  id: string;
  title: string;
  pack: string | null;
  source_url: string | null;
  license: string | null;
  credit: string | null;
  passages: Passage[];
  /** Browse category ("Other" when none). */
  category?: string | null;
  origin?: 'library' | 'documents' | string;
  /** Source PDF on the stick (docs/api.md "Library originals"). */
  original?: ArticleOriginal | null;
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
  | { event: 'show_place'; data: ShowPlace }
  | { event: 'delta'; data: { text: string } }
  | { event: 'verifying'; data: { attempt: number; max: number } }
  | { event: 'retry'; data: { attempt: number; max: number } }
  | { event: 'verification'; data: VerificationEvent }
  | { event: 'sources'; data: { sources: Source[] } }
  | { event: 'done'; data: { status: MessageStatus } }
  | { event: 'error'; data: { message: string } };

// Library browse (docs/api.md "Library browse").

export interface BrowseCategory {
  name: string;
  article_count: number;
}

export interface BrowsePack extends PackInfo {
  categories: BrowseCategory[];
}

export interface BrowseIndex {
  packs: BrowsePack[];
  documents: { count: number };
}

export interface BrowseArticle {
  id: string;
  title: string;
  pack: string | null;
  category: string | null;
  source_url: string | null;
  license: string | null;
  credit: string | null;
  origin: 'library' | 'documents' | string;
  passage_count: number;
}

export interface BrowsePage {
  total: number;
  offset: number;
  articles: BrowseArticle[];
}

/** Article count per first letter: "A" to "Z" and "#". Letters with none are left out. */
export type LetterCounts = Record<string, number>;

// ---------- maps (docs/api.md "Maps") ----------

export interface MapLayer {
  kind: 'basemap' | 'hillshade' | 'contours' | 'overlays' | string;
  file: string;
  url: string;
  size_bytes: number;
  min_zoom: number;
  max_zoom: number;
  tile_type: string;
  bounds: [number, number, number, number];
}

export interface MapRegion {
  id: string;
  name: string;
  built: string | null;
  bounds: [number, number, number, number] | null;
  center: [number, number] | null;
  layers: MapLayer[];
  gazetteer: { file: string; size_bytes: number; place_count: number } | null;
  /** Road graph for directions. Older servers omit it. */
  roads?: { file: string; size_bytes: number } | null;
  size_bytes: number;
  attribution: string[];
  /** Tile schema: `prepstick` (our regional packs) or `protomaps`. Older servers omit it. */
  schema?: string;
  /** The world overview: drawn under the detailed regions, searched after them. */
  overview?: boolean;
}

export interface MapPacks {
  regions: MapRegion[];
  attribution: string;
  attribution_md: string;
}

export interface Place {
  name: string;
  kind: string;
  lat: number;
  lon: number;
  region: string;
  distance_km?: number;
  /** Region and country, for places from the world list. */
  area?: string;
  /** From the world overview, outside every detailed region's list. */
  overview?: boolean;
}

export interface Pin {
  id: string;
  name: string;
  note: string;
  lat: number;
  lon: number;
  created_at: string;
  updated_at: string | null;
}

export interface Here {
  lat: number;
  lon: number;
  set_at: string;
}

export interface PinFile {
  version: number;
  pins: Pin[];
  here: Here | null;
}

/** A place with straight-line distance and compass direction from a point. */
export interface NearPlace {
  name: string;
  kind: string;
  lat: number;
  lon: number;
  distance_km: number;
  direction: string;
}

/** GET /api/maps/spot */
export interface SpotResponse {
  lat: number;
  lon: number;
  region: string | null;
  /** The spot is outside every detailed region; nearby and nearest are then empty unless `overview`. */
  outside_region?: boolean;
  /** Outside every detailed region but on the world map: towns from the world list only. */
  overview?: boolean;
  /** "No detailed map here. ..." when `overview` is set; inside a region whose place list has few safety places, a note saying so. */
  notice?: string | null;
  nearby: NearPlace[];
  /** settlement, hospital, shelter, drinking_water, fire_station, police, pharmacy (missing when none). */
  nearest: Record<string, NearPlace>;
}

/** Sent when the model calls find_place: open the map here. */
export interface ShowPlace {
  name: string;
  kind: string;
  lat: number;
  lon: number;
  zoom: number;
  /** Set by get_directions: link to the route instead of the place. */
  route?: {
    /** [lat, lon] */
    from: [number, number];
    from_name: string;
    to: [number, number];
    profile: 'car' | 'foot';
    distance_m: number;
    time_s: number;
  } | null;
}
