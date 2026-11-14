import { describe, expect, it } from 'vitest';
import { addPhotos, fitSize, MAX_PHOTOS, photoUrl } from './photos';
import { applyCheckEvent, PHOTO_NOTICE, showPhotoNotice } from './answer';
import type { UiMessage } from './chat.svelte';

describe('photos', () => {
  it('fits the longest side and never enlarges', () => {
    expect(fitSize(4000, 3000)).toEqual({ width: 2048, height: 1536 });
    expect(fitSize(1000, 3000, 1000)).toEqual({ width: 333, height: 1000 });
    expect(fitSize(640, 480)).toEqual({ width: 640, height: 480 });
    expect(fitSize(0, 10)).toEqual({ width: 0, height: 0 });
  });

  it('keeps at most the limit and says when some were left out', () => {
    expect(addPhotos([1, 2], [3])).toEqual({ photos: [1, 2, 3], overflow: false });
    const r = addPhotos([1, 2, 3], [4, 5]);
    expect(r.photos).toHaveLength(MAX_PHOTOS);
    expect(r.overflow).toBe(true);
  });

  it('builds the stored photo URL', () => {
    expect(photoUrl('abc', 'def')).toBe('/api/chats/abc/images/def');
  });
});

describe('photo notice', () => {
  const answer = (over: Partial<UiMessage> = {}): UiMessage => ({
    id: 'a',
    role: 'assistant',
    content: 'x',
    sources: [],
    created_at: '',
    status: 'complete',
    ...over,
  });

  it('has the fixed wording', () => {
    expect(PHOTO_NOTICE).toBe('Photo identification is often wrong. Never eat, touch, or treat based on a photo.');
  });

  it('follows the server for finished answers and always shows while a photo answer streams', () => {
    expect(showPhotoNotice(answer({ photo_notice: true }))).toBe(true);
    expect(showPhotoNotice(answer({ photo_notice: false }), true)).toBe(false);
    expect(showPhotoNotice(answer({ streaming: true }), true)).toBe(true);
    expect(showPhotoNotice(answer({ status: 'stopped' }), true)).toBe(true);
    expect(showPhotoNotice(answer({ streaming: true }), false)).toBe(false);
    expect(showPhotoNotice({ ...answer({ photo_notice: true }), role: 'user' })).toBe(false);
  });

  it('takes photo_notice from the verification event', () => {
    const m = answer({ streaming: true });
    applyCheckEvent(m, {
      event: 'verification',
      data: { status: 'verified', attempts: 1, high_risk: false, topics: [], judge_ms: 1, added_ms: 1, photo_notice: true },
    });
    expect(m.photo_notice).toBe(true);
  });
});
