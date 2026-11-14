import { describe, expect, it } from 'vitest';
import { clock, encodeWav, fileNameFor, insertTranscript } from './voice';

describe('voice', () => {
  it('writes a 16 kHz mono 16-bit WAV', () => {
    const buf = encodeWav(new Float32Array([0, 0.5, -1, 2]));
    const v = new DataView(buf);
    const text = (at: number, n: number) => String.fromCharCode(...new Uint8Array(buf, at, n));
    expect(buf.byteLength).toBe(44 + 8);
    expect(text(0, 4)).toBe('RIFF');
    expect(text(8, 8)).toBe('WAVEfmt ');
    expect(v.getUint16(22, true)).toBe(1);
    expect(v.getUint32(24, true)).toBe(16000);
    expect(v.getUint16(34, true)).toBe(16);
    expect(v.getUint32(40, true)).toBe(8);
    expect(v.getInt16(46, true)).toBe(16384);
    expect(v.getInt16(48, true)).toBe(-32767);
    // Clipped, not wrapped.
    expect(v.getInt16(50, true)).toBe(32767);
  });

  it('adds dictation to the composer text without sending', () => {
    expect(insertTranscript('', ' How do I purify water? ')).toBe('How do I purify water?');
    expect(insertTranscript('My question:', 'is it safe')).toBe('My question: is it safe');
    expect(insertTranscript('Line one\n', 'two')).toBe('Line one\ntwo');
    expect(insertTranscript('keep', '   ')).toBe('keep');
  });

  it('formats the timer and names uploads', () => {
    expect(clock(0)).toBe('0:00');
    expect(clock(7.9)).toBe('0:07');
    expect(clock(125)).toBe('2:05');
    expect(fileNameFor(new Blob([], { type: 'audio/wav' }))).toBe('recording.wav');
    expect(fileNameFor(new Blob([], { type: 'audio/mp4' }))).toBe('recording.m4a');
    expect(fileNameFor(new Blob([], { type: 'audio/webm;codecs=opus' }))).toBe('recording.webm');
  });
});
