# Photo decode limits: 40 megapixels, one decode at a time

- Date: 2026-11-14
- Status: accepted (changes the decoder limits in `2026-11-14-chat-photos.md`)

## Decision

- A photo whose header claims more than 40,000,000 pixels (or more than 12,000 pixels a side) is refused with `400 bad_request` before any pixel is decoded.
- The decoder's allocation cap is 192 MB (was 512 MB). 40 MP of 8-bit RGBA is 160 MB.
- Photos are decoded one at a time across all requests (`images::DECODE_SLOT`, a semaphore with one permit). Every photo in a message is checked and shrunk before any is written; when one fails, none is kept, and photos saved for a message that then cannot be stored are removed.
- Shrinking uses area averaging straight to 1024 pixels (`thumbnail`), and the EXIF turn is applied after shrinking, so no second full-size copy is made.

## Why

The verifier sent PNGs of a few hundred KB that claim 11,999 x 11,999 pixels; each passed the old limits and drove the server to 2.1 GB RSS. On the 8 GB baseline that pushes the model out of memory.

Measured on the M3 Max with the 4B model loaded (server RSS at rest about 570 MB, `scratchpad/fix-z1/bomb.py`):

| Upload | Before (verifier) | After |
|---|---|---|
| 11,999 x 11,999 RGB, 0.4 MB file | accepted, RSS up to 2.1 GB | `400` in under 0.1 s, RSS 567 MB |
| 11,000 x 11,000 RGBA, 8,000 x 8,000 RGBA16, 20,000 x 100, header claiming 50,000 x 50,000 | accepted or decoded | `400` in under 0.1 s, no growth |
| 6,300 x 6,300 RGB (39.7 MP) | | accepted, peak 685 MB |
| 6,300 x 6,300 RGBA (39.7 MP) | | accepted, peak 840 MB |
| 4 requests at once, 4 photos of 6,300 x 6,300 RGBA each | | all accepted in 26.8 s, peak 886 MB |

A phone camera saves 12 MP by default (48 MP sensors bin to 12 MP; the full 48 MP mode is opt-in), and the UI converts photos to JPEG in the browser first, so 40 MP refuses no ordinary photo. Alternatives that lost: a lower side limit only (a long thin image can still be large, and 12,000 x 12,000 is 144 MP); a decode pool of two (the gain is small and the 8 GB baseline has no memory to spare).
