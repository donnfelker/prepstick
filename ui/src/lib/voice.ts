// Voice input (docs/api.md "Voice input", docs/decisions/2026-11-14-voice-input-ui.md).
//
// On the computer (http://127.0.0.1 is a secure context) the browser records with
// MediaRecorder. On a phone over Wi-Fi (plain http to a LAN address, not a secure
// context) the microphone API is off, so the phone records with its file input
// (`accept="audio/*" capture`) instead. Either way the recording is turned into a 16 kHz
// mono WAV here when the browser can decode it (Chrome records WebM/Opus, which the
// server cannot read), then sent to POST /api/transcribe. The text goes into the
// composer; nothing is sent to the chat.

/** Longest recording, in seconds (the server's limit). */
export const MAX_RECORD_SECONDS = 120;
export const SAMPLE_RATE = 16_000;

export const MIC_DENIED =
  'Prep Stick cannot use the microphone. Allow it in the browser (the icon in the address bar), then try again.';
export const MIC_MISSING = 'No microphone was found on this computer.';
export const MIC_FAILED = 'The microphone could not be started.';

/** Live recording works here: a secure context with the microphone API. */
export function canRecordLive(): boolean {
  return (
    typeof window !== 'undefined' &&
    window.isSecureContext === true &&
    typeof navigator !== 'undefined' &&
    typeof navigator.mediaDevices?.getUserMedia === 'function' &&
    typeof MediaRecorder !== 'undefined'
  );
}

/** 16-bit PCM mono WAV from samples in [-1, 1]. */
export function encodeWav(samples: Float32Array, rate = SAMPLE_RATE): ArrayBuffer {
  const buf = new ArrayBuffer(44 + samples.length * 2);
  const v = new DataView(buf);
  const ascii = (at: number, s: string) => {
    for (let i = 0; i < s.length; i++) v.setUint8(at + i, s.charCodeAt(i));
  };
  ascii(0, 'RIFF');
  v.setUint32(4, 36 + samples.length * 2, true);
  ascii(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true); // PCM
  v.setUint16(22, 1, true); // mono
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  ascii(36, 'data');
  v.setUint32(40, samples.length * 2, true);
  for (let i = 0; i < samples.length; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    v.setInt16(44 + i * 2, Math.round(s * 32767), true);
  }
  return buf;
}

/** "0:07" for 7 seconds. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** Add dictated text to what is already in the composer, with one space between. */
export function insertTranscript(current: string, text: string): string {
  const t = text.trim();
  if (!t) return current;
  if (!current.trim()) return t;
  return /\s$/.test(current) ? current + t : current + ' ' + t;
}

/** A recording as a 16 kHz mono WAV, or `null` when this browser cannot decode it (the
 * server then gets the file as it is and decodes common formats itself). */
export async function toWav16k(blob: Blob): Promise<Blob | null> {
  const Ctx: typeof AudioContext | undefined =
    window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctx || typeof OfflineAudioContext === 'undefined') return null;
  const ctx = new Ctx();
  try {
    const decoded = await ctx.decodeAudioData(await blob.arrayBuffer());
    if (!decoded.duration || decoded.duration > MAX_RECORD_SECONDS + 1) return null;
    const frames = Math.max(1, Math.ceil(decoded.duration * SAMPLE_RATE));
    // Rendering into a 1-channel context mixes the channels down; the browser resamples.
    const off = new OfflineAudioContext(1, frames, SAMPLE_RATE);
    const src = off.createBufferSource();
    src.buffer = decoded;
    src.connect(off.destination);
    src.start();
    const rendered = await off.startRendering();
    return new Blob([encodeWav(rendered.getChannelData(0))], { type: 'audio/wav' });
  } catch {
    return null;
  } finally {
    void ctx.close().catch(() => {});
  }
}

/** File name to send with a blob, by its type. */
export function fileNameFor(blob: Blob): string {
  const t = blob.type;
  if (t.includes('wav')) return 'recording.wav';
  if (t.includes('mp4') || t.includes('m4a') || t.includes('aac')) return 'recording.m4a';
  if (t.includes('mpeg') || t.includes('mp3')) return 'recording.mp3';
  if (t.includes('ogg')) return 'recording.ogg';
  if (t.includes('flac')) return 'recording.flac';
  if (t.includes('webm')) return 'recording.webm';
  return blob instanceof File && blob.name ? blob.name : 'recording';
}

/** One live recording from the microphone. Stops on its own at MAX_RECORD_SECONDS. */
export class LiveRecorder {
  private stream: MediaStream | null = null;
  private rec: MediaRecorder | null = null;
  private chunks: Blob[] = [];
  private done: ((b: Blob | null) => void) | null = null;
  private limit: ReturnType<typeof setTimeout> | null = null;
  startedAt = 0;

  /** Ask for the microphone and start. Throws an Error with a user message. */
  async start(onLimit: () => void): Promise<void> {
    try {
      this.stream = await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
      });
    } catch (e) {
      const name = (e as { name?: string })?.name;
      if (name === 'NotAllowedError' || name === 'SecurityError') throw new Error(MIC_DENIED);
      if (name === 'NotFoundError' || name === 'OverconstrainedError') throw new Error(MIC_MISSING);
      throw new Error(MIC_FAILED);
    }
    this.chunks = [];
    try {
      this.rec = new MediaRecorder(this.stream);
    } catch {
      this.release();
      throw new Error(MIC_FAILED);
    }
    this.rec.ondataavailable = (e) => {
      if (e.data.size) this.chunks.push(e.data);
    };
    this.rec.onstop = () => {
      const type = this.rec?.mimeType || this.chunks[0]?.type || '';
      const blob = this.chunks.length ? new Blob(this.chunks, { type }) : null;
      this.chunks = [];
      this.release();
      this.done?.(blob);
      this.done = null;
    };
    this.rec.start();
    this.startedAt = performance.now();
    this.limit = setTimeout(onLimit, MAX_RECORD_SECONDS * 1000);
  }

  get recording(): boolean {
    return this.rec?.state === 'recording';
  }

  /** Stop and get the recording (null when nothing was recorded). */
  stop(): Promise<Blob | null> {
    if (!this.rec || this.rec.state === 'inactive') {
      this.release();
      return Promise.resolve(null);
    }
    return new Promise((resolve) => {
      this.done = resolve;
      this.rec!.stop();
    });
  }

  /** Stop and throw the recording away. */
  cancel() {
    this.done = null;
    if (this.rec && this.rec.state !== 'inactive') {
      this.rec.onstop = () => this.release();
      this.rec.stop();
    } else {
      this.release();
    }
    this.chunks = [];
  }

  private release() {
    if (this.limit) clearTimeout(this.limit);
    this.limit = null;
    this.stream?.getTracks().forEach((t) => t.stop());
    this.stream = null;
  }
}
