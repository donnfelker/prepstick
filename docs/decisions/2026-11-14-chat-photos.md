# Chat photos: base64 JSON, resized JPEG on the stick, only the newest turn's photos go to the engine

- Date: 2026-11-14
- Status: accepted

## Decision

- Upload: photos ride in the existing send request, `POST /api/chats/{id}/messages` with `images: [{ "data": "<base64 or data: URL>" }]`, up to 4 photos of at most 15 MB each. No separate upload endpoint.
- Types: JPEG, PNG, WebP, detected from the first bytes. HEIC and AVIF are refused with a clear message (`415`). The UI draws every picked photo onto a canvas and sends a JPEG (longest side 2048), so the browser converts HEIC when it can show it (Safari on iPhone and macOS), and uploads stay small over phone Wi-Fi.
- Server processing (`image` crate, pure Rust, JPEG/PNG/WebP features only): EXIF orientation applied, alpha flattened onto white, longest side shrunk to 1024 pixels (Triangle filter), saved as a new JPEG at quality 85. Re-encoding drops all metadata, including the GPS position phones write into photos. Decoder limits: 12,000 pixels a side, 512 MB of decode memory.
- Storage: `data/images/<chat id>/<image id>.jpg` (about 100 to 250 KB each), written with a temp file and a rename; the ids are listed on the user message (`messages.images`, schema migration 4). Deleting the chat deletes the folder. Served at `GET /api/chats/{id}/images/{image_id}` behind the session check.
- Engine: only the photos on the question being answered are sent, as OpenAI `image_url` parts with a `data:image/jpeg;base64,` URL, to the engine on loopback. Earlier user turns with photos are sent as text with a note that a photo was attached there. The model's earlier answer (which describes or transcribes the photo) stays in the history, so follow-up questions still have the content.

## Why

- One request keeps send, stop, and regenerate the same as for text, and the UI's fetch-and-stream code unchanged. Multipart would need a second body parser on the same route; a separate upload step would leave orphan files when a send fails.
- 1024 pixels on the long side is about 550 to 800 image tokens with the Qwen3.5 projector, which read every line of a Nutrition Facts label exactly in A1 and costs about 12 s on four CPU cores. Larger photos cost more prompt time on the CPU baseline for little gain on labels; smaller ones lose small print.
- Resending every earlier photo on each turn would add 12 s or more of CPU prompt time per photo per turn and fill the 16k context after a few photos.
- The `image` crate with only these three decoders adds no C code and no network or TLS code (`cargo deny` passes). HEIC decoders are C libraries (libheif) with patent-encumbered codecs, so HEIC is converted in the browser instead.

## Follow-up

- Measure the stored size and the CPU time of `prepare` on the baseline laptop.
