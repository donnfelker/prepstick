# Origin check on cookie writes, CSP header on HTML, JSON errors everywhere

- Date: 2026-11-06
- Status: accepted

## Decision

- A request with a method other than `GET`, `HEAD`, or `OPTIONS` that authenticates with the session cookie must carry `Origin: http://127.0.0.1:<port>` or `http://localhost:<port>`; when `Origin` is missing, `Sec-Fetch-Site: same-origin` is accepted. Anything else is `403 bad_origin`. Requests with the `X-Prepstick-Token` header skip the check.
- Every HTML response (the app, the placeholder, the not-authorized page, error pages) gets `Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; child-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. The `<meta>` CSP in `ui/index.html` stays; browsers enforce both.
- JSON bodies are read with `ApiJson<T>`, whose rejection is `400 bad_request` in the standard error shape. Any other non-JSON error on an `/api/` path (axum's 405, a 413 from a body limit) is rewritten into that shape by the guard.

## Why

A page served from another port on 127.0.0.1 (any local dev server, or a malicious local app) is same-site with Prep Stick, so the `SameSite=Strict` cookie is sent with its form posts: it could POST `/api/quit` or DELETE documents. Browsers send `Origin` on every non-GET request, so requiring it to match is a reliable CSRF check without a CSRF token in the UI. The token header cannot be sent cross-origin without a CORS preflight, which the server never answers.

The CSP header adds `frame-ancestors 'none'` (not allowed in a meta tag) and covers pages that have no meta tag. `'unsafe-inline'` for styles is needed by Svelte style bindings and MapLibre; scripts stay `'self'` only, with no `unsafe-eval`. Checked in headless Chrome 2026-11-06: the home, library, map (MapLibre canvas renders), and settings routes load with no CSP or console errors.
