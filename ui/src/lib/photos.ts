// Photos picked in the composer. Each one is drawn onto a canvas and sent as a JPEG:
// the browser converts formats it can show (HEIC on Safari), and uploads stay small over
// phone Wi-Fi. The server shrinks it again to 1024 px (docs/decisions/2026-11-14-chat-photos.md).

/** Photos per message (the server's limit). */
export const MAX_PHOTOS = 4;
/** Longest side sent to the server. */
export const SEND_MAX_SIDE = 2048;
const JPEG_QUALITY = 0.9;

export const PHOTO_TYPE_ERROR = 'That photo could not be opened in this browser. Try a JPEG or PNG.';
export const PHOTO_COUNT_ERROR = `You can add up to ${MAX_PHOTOS} photos to one message.`;

/** The size to draw at: the longest side at most `max`, never enlarged. */
export function fitSize(width: number, height: number, max = SEND_MAX_SIDE): { width: number; height: number } {
  if (width <= 0 || height <= 0) return { width: 0, height: 0 };
  const scale = Math.min(1, max / Math.max(width, height));
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/** Add picked photos to the list, up to the limit. Returns the new list and whether any were left out. */
export function addPhotos<T>(current: T[], picked: T[], max = MAX_PHOTOS): { photos: T[]; overflow: boolean } {
  const room = Math.max(0, max - current.length);
  return { photos: [...current, ...picked.slice(0, room)], overflow: picked.length > room };
}

async function decode(file: Blob): Promise<CanvasImageSource & { width: number; height: number }> {
  if (typeof createImageBitmap === 'function') {
    try {
      return await createImageBitmap(file, { imageOrientation: 'from-image' });
    } catch {
      // Fall back to an <img>, which some browsers decode more formats with.
    }
  }
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.decoding = 'async';
    img.src = url;
    await img.decode();
    return Object.assign(img, { width: img.naturalWidth, height: img.naturalHeight });
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** A picked file as a JPEG `data:` URL, at most SEND_MAX_SIDE a side. Throws PHOTO_TYPE_ERROR. */
export async function toJpegDataUrl(file: Blob): Promise<string> {
  let src;
  try {
    src = await decode(file);
  } catch {
    throw new Error(PHOTO_TYPE_ERROR);
  }
  const { width, height } = fitSize(src.width, src.height);
  if (!width) throw new Error(PHOTO_TYPE_ERROR);
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error(PHOTO_TYPE_ERROR);
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, width, height);
  ctx.drawImage(src, 0, 0, width, height);
  if ('close' in src && typeof src.close === 'function') src.close();
  return canvas.toDataURL('image/jpeg', JPEG_QUALITY);
}

/** URL of a stored chat photo. */
export function photoUrl(chatId: string, imageId: string): string {
  return `/api/chats/${encodeURIComponent(chatId)}/images/${encodeURIComponent(imageId)}`;
}
